"""Does `sin` miss what a slow and simple program finds?

python small.py ROOM [PAIRS] [SEED]      needs dbt-duckdb in the same Python, `sin` in SIN and `duckdb` in DUCKDB

Writes pairs of models by lot: a query, and the same query with one thing in it changed. Do the two give the same rows? Two parties answer.
`sin same` is one of them. The other one shares no code and no idea with it: it fills the tables with every database that has at most two rows in
each of them, or with SAMPLE of these and of larger ones by lot, runs both queries on each, one after the other, and compares the rows.

- Both find a difference: fine.
- Only the slow one does: `sin` has missed it.
- Only `sin` does: the rows that it shows are put into the tables, and the two queries have to differ on them.
"""
import collections
import concurrent.futures
import datetime
import itertools
import json
import os
import pathlib
import random
import re
import subprocess
import sys

import duckdb
from changes import EDITS

SAMPLE = 2000
KINDS = {
    "orders": {"order_id": "integer", "customer_id": "integer", "amount": "integer", "status": "varchar", "ordered_on": "date"},
    "customers": {"customer_id": "integer", "country": "varchar", "since": "date"},
}
PROJECT = """
name: small
version: "1.0"
profile: small
on-run-start:
  - create schema if not exists clean
  - create schema if not exists dirty
  - create or replace table clean.orders as select * from (values (1, 1, 5, 'paid', date '2026-01-10')) t(order_id, customer_id, amount, status, ordered_on)
  - create or replace table clean.customers as select * from (values (1, 'CZ', date '2025-12-01')) t(customer_id, country, since)
  - create or replace table dirty.orders as select * from clean.orders
  - create or replace table dirty.customers as select * from clean.customers
models:
  +materialized: view
"""
PROFILE = "small: {target: small, outputs: {small: {type: duckdb, path: small.duckdb}}}\n"
SOURCES = """
sources:
  - name: clean
    tables:
      - name: orders
        columns:
          - {name: order_id, data_tests: [unique, not_null]}
      - name: customers
        columns:
          - {name: customer_id, data_tests: [unique, not_null]}
  - name: dirty
    tables: [{name: orders}, {name: customers}]
"""

# What means the same to most people. It often does not when a value is missing.
WORDS = [
    (r"(\w+\.\w+) <> ('\w+'|\d+)", r"not \1 = \2"), (r"(\w+\.\w+) in \('(\w+)', '(\w+)'\)", r"(\1 = '\2' or \1 = '\3')"), (r"coalesce\((\w+\.\w+), (\w+)\)", r"case when \1 is null then \2 else \1 end"),
    (r"count\(\*\)", "sum(1)"), (r"(\w+\.\w+) between (\S+) and (\d+)", r"(\1 >= \2 and \1 <= \3)"), (r"else 0 end", "end"), (r"\brank\(", "dense_rank("), (r"\brow_number\(", "rank("),
    (r"\bunion all\b", "union"), (r"'pa%'", "'p%'"), (r"'paid'", "'Paid'"), (r"partition by (\w+)\.customer_id", r"partition by \1.status"), (r"coalesce\((\w+\.\w+), \w+\)", r"\1"),
    (r"\A(.*)\Z", r"with q as (\1) select * from q"), (r"\bnot exists \(select 1 from (\S+) c where c.customer_id = o.customer_id", r"o.customer_id not in (select c.customer_id from \1 c where true"),
    (r"group by all", "group by 1"), (r"order by (\S+) desc", r"order by \1 desc nulls last"), (r"rows between", "range between"), (r"\bcount\(distinct (\S+)\)", r"count(\1)"),
]


def asks(r, joined):
    """A question about one row, as in WHERE or CASE."""
    n, day = r.choice([3, 10, 100]), r.choice(["2026-01-01", "2026-02-10"])
    some = [
        f"o.amount > {n}", f"o.amount >= {n}", f"o.amount between {n} and {n + 4}", f"o.amount <> {n}", f"o.amount % 2 = 0", f"coalesce(o.amount, 0) = 0", "o.status = 'paid'", "o.status <> 'cancelled'",
        "o.status in ('paid', 'sent')", "o.status not in ('cancelled')", "o.status is not null", "o.status like 'pa%'", "upper(o.status) = 'PAID'", "length(o.status) > 4", f"o.ordered_on >= date '{day}'",
        f"o.ordered_on < date '{day}'", "date_trunc('month', o.ordered_on) = date '2026-02-01'", "o.customer_id is not null", "extract(dow from o.ordered_on) in (0, 6)",
    ]
    if joined:
        some += ["c.country = 'CZ'", "c.country is null", "c.since <= o.ordered_on", "coalesce(c.country, '?') <> 'DE'", "o.ordered_on - c.since > 30", "c.customer_id is null"]
    how = r.random()
    one, two = r.sample(some, 2)
    return f"{one} and {two}" if how < 0.3 else f"({one} or {two})" if how < 0.45 else f"not ({one})" if how < 0.5 else one


def adds(r, joined):
    """A number about many rows."""
    if_ = asks(r, joined)
    return r.choice([
        "sum(o.amount)", "sum(o.amount)", "count(*)", "count(o.amount)", "count(distinct o.customer_id)", "max(o.amount)", "min(o.ordered_on)", "avg(o.amount)", "coalesce(sum(o.amount), 0)", f"count(*) filter (where {if_})",
        f"sum(case when {if_} then o.amount else 0 end)", f"sum(case when {if_} then o.amount end)", f"max(case when {if_} then o.ordered_on end)", f"bool_or({if_})", "sum(o.amount) / count(*)", "count(distinct o.status)",
    ])


def query(r):
    """A query as people write them."""
    source = r.choice(["clean", "dirty"])
    orders, customers = f"{{{{ source('{source}', 'orders') }}}}", f"{{{{ source('{source}', 'customers') }}}}"
    both = f"{orders} o {r.choice(['join', 'join', 'left join', 'left join', 'full join'])} {customers} c on c.customer_id = o.customer_id" + r.choice(["", "", "", " and c.country <> 'DE'", " and o.status = 'paid'"])
    joined = r.random() < 0.5
    rows, where = both if joined else f"{orders} o", r.choice(["", f" where {asks(r, joined)}", f" where {asks(r, joined)}"])
    by = r.choice(["o.customer_id", "o.status", "date_trunc('month', o.ordered_on)"] + ["c.country", "coalesce(c.country, 'none')"] * 2 * joined)
    order = r.choice(["o.ordered_on desc", "o.amount desc", "o.ordered_on", "o.amount"]) + ", o.order_id"
    rank = r.choice(["row_number", "rank", "dense_rank"])
    return r.choice([
        lambda: f"select {by} as part, {adds(r, joined)} as one, {adds(r, joined)} as two from {rows}{where} group by all{r.choice(['', '', ' having count(*) > 1', ' having sum(o.amount) > 10'])}",
        lambda: f"select {by} as part, {adds(r, joined)} as one from {rows}{where} group by all",
        lambda: f"select {adds(r, joined)} as one, {adds(r, joined)} as two from {rows}{where}",
        lambda: f"select o.order_id, o.amount, o.status from {orders} o{r.choice(['', ' where ' + asks(r, False)])} qualify row_number() over (partition by o.customer_id order by {order}) = 1",
        lambda: f"select o.order_id, o.amount from {orders} o qualify {rank}() over (order by {order}) <= {r.choice([1, 2])}",
        lambda: f"select o.order_id, o.amount from {orders} o where {r.choice(['', 'not '])}exists (select 1 from {customers} c where c.customer_id = o.customer_id and {r.choice(['c.country = ' + repr('CZ'), 'c.since <= o.ordered_on', 'c.country is not null'])})",
        lambda: f"select o.order_id from {orders} o where o.customer_id {r.choice(['', 'not '])}in (select c.customer_id from {customers} c where {r.choice(['c.country = ' + repr('CZ'), 'c.since < date ' + repr('2026-01-01')])})",
        lambda: f"select o.customer_id, 'order' as what from {orders} o{r.choice(['', ' where ' + asks(r, False)])} union{r.choice(['', ' all'])} select c.customer_id, {r.choice([repr('order'), repr('customer')])} from {customers} c",
        lambda: f"select case when o.amount > 100 then 'high' when o.amount > {r.choice([10, 50])} then 'middle' else 'low' end as band, {adds(r, joined)} as one from {rows}{where} group by all",
        lambda: f"select o.order_id, sum(o.amount) over (partition by o.customer_id order by o.ordered_on, o.order_id rows between unbounded preceding and current row) as so_far from {orders} o{r.choice(['', ' where ' + asks(r, False)])}",
        lambda: f"select o.order_id, o.amount - lag(o.amount) over (partition by {r.choice(['o.customer_id', 'o.status'])} order by o.ordered_on, o.order_id) as more from {orders} o",
        lambda: f"select o.order_id, coalesce(c.country, 'none') as country, coalesce(o.amount, 0) as amount from {both}{r.choice(['', ' where ' + asks(r, True)])}",
        lambda: f"with each_customer as (select o.customer_id, {r.choice(['sum(o.amount)', 'count(*)', 'max(o.amount)'])} as total from {orders} o{r.choice(['', ' where ' + asks(r, False)])} group by all) select c.country, {r.choice(['avg', 'max', 'sum'])}(e.total) as total from each_customer e {r.choice(['join', 'left join'])} {customers} c on c.customer_id = e.customer_id group by all",
        lambda: f"select {r.choice(['distinct ', ''])}{by} as part, o.status from {rows}{where}",
        lambda: f"select o.order_id, round(100.0 * o.amount / sum(o.amount) over (partition by {r.choice(['o.customer_id', 'o.status'])}), 2) as share from {orders} o where o.amount > 0",
    ])()


def pair(seed):
    """A query, the same with one thing changed, and what was changed."""
    r = random.Random(seed)
    while True:
        before = query(r)
        places = [(m, new) for old, new in r.sample(EDITS + WORDS, 8) for m in re.finditer(old, before, re.I | re.S) if "source(" not in m[0] or m[0] == before]
        if places:
            m, new = r.choice(places)
            put = new(m) if callable(new) else m.expand(new)
            after = before[: m.start()] + put + before[m.end() :]
            if after != before:
                return before, after, f"`{m[0][:60]}` -> `{put[:60]}`"


def values(sql, table, column):
    """What a column may hold: what the two queries compare it with, and the values beside that."""
    kind = KINDS[table][column]
    if kind == "date":
        named = [datetime.date.fromisoformat(d) for d in re.findall(r"'(\d{4}-\d\d-\d\d)'", sql)] or [datetime.date(2026, 1, 15)]
        return sorted({d + datetime.timedelta(n) for d in named for n in (-1, 0, 1)}) + [None]
    if kind == "varchar":
        return ["CZ", "DE", "FR", None] if column == "country" else sorted({"paid", "sent", *(t for t in re.findall(r"'(\w+)'", sql) if t.islower() or t == "Paid")} - {"month", "none", "order", "customer", "high", "middle", "low"}) + ["pan", None]
    if column == "amount":
        return sorted({n + d for n in map(int, re.findall(r"(?<![\w.'-])\d+(?![\w.'-])", sql)) if n < 1000 for d in (-1, 0, 1)} | {1, 7}) + [None]
    return [1, 2, None]


def databases(sql, clean, r):
    """All with at most two rows in each table, if there are no more than SAMPLE. Otherwise that many by lot, some of them with three rows."""
    pools = {}
    for table, columns in KINDS.items():
        used = [c for c in columns if re.search(rf"\b[a-z]\.{c}\b", sql)]
        pools[table] = [values(sql, table, c) if c in used else [1 if kind == "integer" else "CZ" if kind == "varchar" else datetime.date(2026, 1, 10)] for c, kind in columns.items()]
    allowed = lambda rows: not clean or (len({row[0] for row in rows}) == len(rows) and all(row[0] is not None for row in rows))
    count = 1
    for pool in pools.values():
        n = 1
        for p in pool:
            n *= len(p)
        count *= 1 + n + n * (n + 1) // 2
    if count <= SAMPLE:
        contents = [[rows for size in range(3) for rows in itertools.combinations_with_replacement(list(itertools.product(*pool)), size) if allowed(rows)] for pool in pools.values()]
        yield from itertools.product(*contents)
        return
    for _ in range(SAMPLE):
        database = []
        for pool in pools.values():
            few = [r.sample(p, min(len(p), r.choice([1, 2, 3]))) for p in pool]  # so that the same value is often there twice
            rows = [tuple(r.choice(p) for p in few) for _ in range(r.choice([0, 1, 1, 2, 2, 2, 3]))]
            if clean:
                rows = [(i + 1, *row[1:]) for i, row in enumerate(rows)]
            database.append(rows)
        yield tuple(database)


class Slow:
    """Runs two queries on one database after the other."""

    def __init__(self, sqls):
        self.base = duckdb.connect(config={"threads": 1})
        self.base.execute("attach ':memory:' as small")
        for source in ("clean", "dirty"):
            self.base.execute(f"create schema small.{source}")
            for table, columns in KINDS.items():
                self.base.execute(f"create table small.{source}.{table} ({', '.join(f'{c} {k}' for c, k in columns.items())})")
        self.sqls, self.source = sqls, "clean" if '"clean"' in sqls[0] else "dirty"

    def differ(self, database):
        self.base.execute("begin")
        for table, rows in zip(KINDS, database):
            if rows:
                self.base.executemany(f"insert into small.{self.source}.{table} values ({', '.join('?' * len(KINDS[table]))})", rows)
        found = [collections.Counter(tuple(round(v, 9) if isinstance(v, float) else v for v in row) for row in self.base.execute(sql).fetchall()) for sql in self.sqls]
        self.base.execute("rollback")
        return found[0] != found[1]


def judge(job):
    room, name, sqls, what = job
    slow, tried, found = Slow(sqls), 0, None
    for database in databases(" ".join(sqls), slow.source == "clean", random.Random(name)):
        tried += 1
        if slow.differ(database):
            found = database
            break
    done = subprocess.run([os.environ["SIN"], "same", name, f"{name}_b", "--json", "--jobs", "1"], cwd=room, capture_output=True, text=True, timeout=120)
    said = json.loads(done.stdout) if done.stdout.startswith("{") else {"models": [], "error": done.stderr}
    model = next(iter(said["models"]), None)
    out = {"pair": name, "change": what, "sql": sqls, "tried": tried, "slow": str(found) if found else None, "seconds": said.get("seconds")}
    if not model or not model["moved"]:
        return out | {"sin": "not checked", "why": str(said.get("error") or said["not_checked"] or model["not_checked"])[:300]}
    if not (model["moved"]["columns"] or model["moved"]["rows"]):
        return out | {"sin": "the same", "databases": model["moved"]["databases"]}
    claim = next(c for c in model["claims"] if c["about"].startswith("gives the same rows"))
    tables = {t["table"].split(".")[-1]: t["rows"] for t in claim["example"]["tables"]}
    database = [[tuple(row.get(c) for c in columns) for row in tables.get(table, [])] for table, columns in KINDS.items()]
    return out | {"sin": "they differ", "true": slow.differ(database), "rows": sum(map(len, database)), "steps": claim["example"]["steps"]}


def main(room, count, seed):
    (room / "models").mkdir(parents=True, exist_ok=True)
    (room / "dbt_project.yml").write_text(PROJECT)
    (room / "profiles.yml").write_text(PROFILE)
    (room / "models" / "sources.yml").write_text(SOURCES)
    changed = {}
    for i in range(count):
        before, after, changed[f"p{i:04}"] = pair(f"{seed} {i}")
        for name, sql in ((f"p{i:04}", before), (f"p{i:04}_b", after)):
            (room / "models" / f"{name}.sql").write_text(sql)
    dbt = "from dbt.cli.main import cli; cli()"
    broken = set()
    for words in (["build", "--threads", "1"], ["docs", "generate"]):
        done = subprocess.run([sys.executable, "-c", dbt, "--no-use-colors", *words, "--profiles-dir", "."], cwd=room, capture_output=True, text=True, env=os.environ | {"DBT_SEND_ANONYMOUS_USAGE_STATS": "false"})
        broken |= set(re.findall(r"Error in model (p\d+)", done.stdout))
    nodes = json.loads((room / "target" / "manifest.json").read_text())["nodes"]
    sqls = {n["name"]: n["compiled_code"] for n in nodes.values() if n["resource_type"] == "model"}
    jobs = [(room, name, [sqls[name], sqls[f"{name}_b"]], what) for name, what in changed.items() if name not in broken]
    count = collections.Counter({"DuckDB does not run one of them": len(broken)})
    with concurrent.futures.ProcessPoolExecutor(int(os.environ.get("POOL", "4"))) as pool, (room / "found.jsonl").open("w") as out:
        for one in pool.map(judge, jobs):
            slow = "the slow one finds a difference" if one["slow"] else "the slow one finds none"
            count[f"{slow}, sin says: {one['sin']}" + ("" if one.get("true", True) else ", AND IT IS NOT TRUE")] += 1
            out.write(json.dumps(one) + "\n")
            if one["slow"] and one["sin"] != "they differ" or not one.get("true", True):
                print(json.dumps(one, indent=1), flush=True)
    for what, n in sorted(count.items()):
        print(f"{n:5}  {what}")


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]).resolve(), int(sys.argv[2]) if len(sys.argv) > 2 else 200, sys.argv[3] if len(sys.argv) > 3 else "1")
