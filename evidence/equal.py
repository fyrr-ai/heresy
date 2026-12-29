"""Pairs of queries that somebody else calls equal. Does `sin same` agree, and is every difference that it shows true?

    python equal.py WORK [NUMBER...]

The pairs come from the tests of the optimizer of Apache Calcite, as the authors of VeriEQL collected them: 397 pairs over six tables, with keys,
foreign keys and columns that are never NULL. They are downloaded and not a part of this repository. It needs dbt-duckdb in the same Python, sin
on the PATH or in SIN, and duckdb on the PATH or in DUCKDB.
"""

import collections, concurrent.futures, hashlib, json, os, pathlib, subprocess, sys, urllib.request

import duckdb, yaml

URL = "https://raw.githubusercontent.com/VeriEQL/VeriEQL/493cbb81000205e33b0623cfd1c39106fa035fae/benchmarks/calcite/calcite2.jsonlines"
SHA = "5fc6e0740134220856e93743147038cacaf22cb9d9823e7d6b8da2b461939ac4"
# Some queries mean the order of the columns that the collection has, and some that of Calcite. It matters to `select *`
EMP = ["EMPNO", "ENAME", "JOB", "MGR", "HIREDATE", "SAL", "COMM", "DEPTNO", "SLACKER", "BIRTHDATE"]
ORDERS = {"calcite": lambda columns: [c for c in EMP if c in columns] or columns, "collection": list}


def tables(schema, order):
    """The SQL that makes the tables. In Calcite the date of an employee is a timestamp in whole seconds."""
    kind = lambda table, c: "TIMESTAMP(0)" if c == "HIREDATE" else schema[table][c]
    for table in schema:
        names = ORDERS[order](schema[table]) if table.startswith("EMP") else schema[table]
        yield table, names, f"({', '.join(f'{c} {kind(table, c)}' for c in names)})"


def tests(constraints):
    """The constraints as tests of dbt: {table: {column: [tests]}}."""
    found = collections.defaultdict(lambda: collections.defaultdict(list))
    for c in constraints:
        ((kind, value),) = c.items()
        columns = [v["value"].split("__") for v in (value if isinstance(value, list) else [value])]
        (table, column), other = columns[0], columns[-1]
        if kind == "foreign":
            found[table][column].append((other[0], other[1]))
        else:
            assert kind in ("primary", "not_null") and len(columns) == 1, c
            found[table][column] += [t for t in (["unique", "not_null"] if kind == "primary" else ["not_null"]) if t not in found[table][column]]
    return found


def reads(node):
    """The tables that a parsed query reads: where in the text, which one, and whether it gets another name."""
    if isinstance(node, dict):
        if node.get("type") == "BASE_TABLE":
            yield node["query_location"], node["table_name"], bool(node["alias"])
        node = list(node.values())
    if isinstance(node, list):
        for part in node:
            yield from reads(part)


def sourced(db, sql, schema, order):
    """The query, but it reads the tables as sources of dbt."""
    parsed = json.loads(db.execute("select json_serialize_sql(?)", [sql]).fetchone()[0])
    text = sql.encode()
    for at, table, named in sorted(set(reads(parsed["statements"])), reverse=True):
        if table.upper() in schema:
            assert text[at:].upper().startswith(table.upper().encode()), (text[at : at + 30], table)
            new = f"{{{{ source('{order}', '{table.upper()}') }}}}" + ("" if named else f" as {table}")
            text = text[:at] + new.encode() + text[at + len(table) :]
    return text.decode()


def project(work, pairs):
    """Writes a dbt project with two models for every pair, and lets dbt build it. Returns why a pair is not in it."""
    schema, left_out, db = pairs[0]["schema"], {}, duckdb.connect()
    create = [f"create schema if not exists {order}" for order in ORDERS]
    create += [f"create or replace table {order}.{t} {columns}" for order in ORDERS for t, _, columns in tables(schema, order)]
    [db.execute(sql) for sql in create]
    (work / "models").mkdir(parents=True, exist_ok=True)
    [old.unlink() for old in (work / "models").iterdir()]
    for pair in pairs:
        best = None
        for order in ORDERS:
            db.execute(f"set schema = '{order}'")
            try:
                names = [[c[0].upper() for c in db.execute(f"describe {sql}").fetchall()] for sql in pair["sql"]]
            except duckdb.Error as error:
                left_out[pair["index"]] = str(error).split("\n")[0]
                break
            best = max(best or (-1, ""), (sum(a == b for a, b in zip(*names)), order), key=lambda b: b[0])
        if pair["index"] not in left_out and len(names[0]) != len(names[1]):
            left_out[pair["index"]] = "the numbers of columns differ"
        if pair["index"] in left_out:
            continue
        pair["order"] = best[1]
        called = ", ".join(f"c{i}" for i in range(len(names[0])))  # what the columns are called does not count
        for side, sql in zip("ab", pair["sql"]):
            sql = sourced(db, sql, schema, pair["order"])
            (work / f"models/{side}{pair['index']}.sql").write_text(f"select * from (\n{sql}\n) as q({called})\n")
    of = tests(pairs[0]["constraint"])
    asked = lambda order, t: t if isinstance(t, str) else {"relationships": {"arguments": {"to": f"source('{order}', '{t[0]}')", "field": t[1]}}}
    described = lambda order, t: {"name": t, "columns": [{"name": c, "data_tests": [asked(order, x) for x in all]} for c, all in of[t].items()]}
    sources = [{"name": order, "tables": [described(order, t) for t in schema]} for order in ORDERS]
    (work / "models/sources.yml").write_text(yaml.safe_dump({"sources": sources}, sort_keys=False))
    (work / "dbt_project.yml").write_text(yaml.safe_dump({"name": "equal", "version": "1.0", "profile": "equal", "on-run-start": create}))
    output = {"type": "duckdb", "path": "target/equal.duckdb", "threads": 8}
    (work / "profiles.yml").write_text(yaml.safe_dump({"equal": {"target": "here", "outputs": {"here": output}}}))
    for args in (["build"], ["docs", "generate"]):
        subprocess.run([pathlib.Path(sys.executable).with_name("dbt"), "--quiet", *args, "--profiles-dir", "."], cwd=work, stdin=subprocess.DEVNULL, check=False)
    return left_out


def ask(work, pair):
    sin = [os.environ.get("SIN", "sin"), "same", f"a{pair['index']}", f"b{pair['index']}", "--json"]
    run = subprocess.run(sin, cwd=work, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    return pair, json.loads(run.stdout) if run.stdout.startswith("{") else {"error": run.stderr}


def true(pair, example):
    """Do the queries give different rows on the tables that sin shows, and may the tables look like that? Only DuckDB has a part in this."""
    db = duckdb.connect()
    shown = {x["table"].upper().split(".")[-1]: x["rows"] for x in example["tables"]}
    for t, names, columns in tables(pair["schema"], pair["order"]):
        db.execute(f"create table {t} {columns}")
        [db.execute(f"insert into {t} values ({', '.join('?' * len(names))})", [row.get(c.lower(), row.get(c)) for c in names]) for row in shown.get(t, [])]
    for t, columns in tests(pair["constraint"]).items():
        for c, test in ((c, test) for c, asked in columns.items() for test in asked):
            if not isinstance(test, str) and test[0] not in shown:
                continue  # neither of the queries reads that table, so it can hold every key
            broken = {"not_null": f"{c} is null", "unique": f"{c} in (select {c} from {t} group by {c} having count(*) > 1)"}
            broken = broken[test] if isinstance(test, str) else f"{c} not in (select {test[1]} from {test[0]} where {test[1]} is not null)"
            if db.execute(f"select 1 from {t} where {broken}").fetchall():
                return False
    # a floating point number counts to the twelfth digit, as in sin
    cell = lambda v: f"{v:.11e}" if isinstance(v, float) else v
    a, b = (collections.Counter(tuple(map(cell, row)) for row in db.execute(sql).fetchall()) for sql in pair["sql"])
    return a != b


def main(work, numbers):
    work = pathlib.Path(work).resolve()
    work.mkdir(parents=True, exist_ok=True)
    data = work / "pairs.jsonlines"
    if not data.exists():
        data.write_bytes(urllib.request.urlopen(URL, timeout=60).read())
    assert hashlib.sha256(data.read_bytes()).hexdigest() == SHA
    pairs = [json.loads(line) for line in data.read_text().splitlines()]
    [pair.update(sql=[sql.replace("$", "_") for sql in pair["pair"]]) for pair in pairs]  # `EXPR$0` is a name in Calcite
    left_out = project(work, pairs)
    pairs = [p for p in pairs if p["index"] not in left_out and (not numbers or str(p["index"]) in numbers)]
    count, notes = collections.Counter({"not taken by DuckDB": len(left_out)}), [(i, "not taken by DuckDB", why) for i, why in left_out.items()]
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for pair, said in pool.map(lambda p: ask(work, p), pairs):
            model = next((m for m in said.get("models", []) if m["moved"]), None)
            if not model:
                notes.append((pair["index"], "not compared", said.get("error") or said["not_checked"][0]["why"]))
            elif not (model["moved"]["columns"] or model["moved"]["rows"]):
                notes.append((pair["index"], "the same", ""))
            else:
                example = next(c["example"] for c in model["claims"] if c["example"] and c["example"]["other"])
                notes.append((pair["index"], "they differ" if true(pair, example) else "WRONG: they do not differ", "; ".join(example["steps"])))
            count[notes[-1][1]] += 1
    [print(*note, sep="\t") for note in sorted(notes) if note[1] != "the same"]
    print(dict(count))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
