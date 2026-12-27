"""Every operator and function on awkward values: python3 tests/functions.py

1. as a value of a row it says the same on both engines, and what plain decimal arithmetic in Python says;
2. as a number over many rows (`sum(a) * 0.5`), and asked of whole groups (`(a per id) * 0.5`), it says what the row says;
3. it has the type that `sin describe` promises.
"""
import json, os, re, subprocess, sys, tempfile
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor
from decimal import ROUND_HALF_UP, Decimal as D

HERE = os.path.dirname(os.path.abspath(__file__))
HERESY = os.environ.get("HERESY", os.path.join(HERE, "../target/release/sin"))

# written in the language, and in Python where that is another text; a, b: decimal, f: float, n: int, none: int or null
ARITHMETIC = [
    "a + b", "a - b", "a * b", "a / b", "a / n", "b / a", "n / 2", "2 / n", "1 / f", "a / 0", "a / 1.2", "n / 0.4", "f / 0.1", "-a", "-n * 2",
    "n * 0.5", "n * 1.21", "a * 1.21", "f * 0.1", "f * n", "a * f", "a * 1.255 * 1.21", "n + 0.5", "0.25 - n", "a + 0.125", "f + a", "f - 0.1", "n - a",
    "n % 3", "a % 0.4", "n % 0.4", "b % a", "f % 0.4", "a % n", "a % 0",
    ("round(a)", "half(a, 0)"), ("round(a, 1)", "half(a, 1)"), ("round(a * 1.255, 2)", "half(a * D('1.255'), 2)"), ("round(n * 0.5)", "half(n * D('0.5'), 0)"),
    ("round(f)", "half(f, 0)"), ("round(f, 1)", "half(f, 1)"), ("floor(a)", "floor(a)"), ("ceil(a)", "-floor(-a)"), ("floor(f)", "floor(f)"), ("ceil(f)", "-floor(-f)"),
    ("abs(a)", "abs(a)"), ("abs(f - a)", "abs(f - a)"), ("int(f)", "D(int(f))"), ("int(a)", "D(int(a))"), ("float(a)", "a"), ("float(n) / 3", "n / 3"),
    ("greatest(a, b)", "max(a, b)"), ("greatest(a, 0.5)", "max(a, D('0.5'))"), ("greatest(f, a)", "max(f, a)"), ("least(n, 0.5)", "min(n, D('0.5'))"), ("least(a, n, f)", "min(a, n, f)"),
    ("none else 7", "7 if none is None else none"), ("none else 0.5", "D('0.5') if none is None else none"), ("none else a", "a if none is None else none"), ("none else f", "f if none is None else none"),
    ("none + 1", "None if none is None else none + 1"), ("none * 0.5 else -1", "D(-1) if none is None else none * D('0.5')"),
    ("case when n > 0 then a else b end", "a if n > 0 else b"), ("case when n > 0 then n else 0.5 end", "n if n > 0 else D('0.5')"), ("case when n > 0 then a else f end", "a if n > 0 else f"),
    ("case when n > 1 then n when n > 0 then a end", "n if n > 1 else a if n > 0 else None"), ("case when a = 2.5 then 1 else 0 end", "int(a == D('2.5'))"),
    ("case when f in (0.05, 1.5) then 1 else 0 end", "int(f in (D('0.05'), D('1.5')))"), ("case when n in (1, 2.5) then 1 else 0 end", "int(n == 1)"),
    ("case when a between 0.05 and 1.45 then 1 else 0 end", "int(D('0.05') <= a <= D('1.45'))"), ("case when none is null then 1 else none end", "1 if none is None else none"),
]
OTHER = """
lower(t) | upper(t) | length(t) | trim(t) | substr(t, 2, 2) | replace(t, 'a', 'b') | concat(t, 'x') | t || 'x' | t like '%a%' | t like 'Ž_%' | t in ('a', 'Žluť') | t not in ('a')
u is null | u is not null | u || 'x' | u = 'a' | u != 'a' | u in ('a', 'b') | u not in ('a') | not (u = 'a') | t = 'back\\slash' | t || '\\n' | replace(t, '\\', '/') | u else 'it''s \\'
day(seen) | week(seen) | month(seen) | quarter(seen) | year(seen) | hour(seen) | weekday(seen) | day(seen) + 30 | day(seen) - d | d + 1 | d - 1 | week(d) | month(d) | weekday(d)
day(seen) = d | day(seen) between d - 1 and d | hours(later - seen) | minutes(later - seen) | seconds(later - seen) | seconds(seen - later)
case when n > 0 then 'yes' when n < 0 then 'no' end | case when u = 'a' then 1 else 0 end | n > 0 and a > 1 | n > 0 or u = 'a' | not (n > 0) | a between 1 and 2 | n in (1, 2) | text(n) | text(t)
2026-01-31 + 1 | n = none | n != none | none is null | greatest(n, none) | least(n, none) | f = a | a > f
sum(a) per t | count() per t | min(d) per t | max(a) per t | avg(a) per t | avg(n) per t | rank(a) per t by a | row(id) per t by u | row(id) per t by seen desc | next(a) per t by seen | previous(d) per t by seen | sum(n) per t by seen, id
first(n) per t by seen | last(n) per t by u | next(id) per t by u | count(distinct n) per t | sum(none) per t | sum(n * 0.5) per t | a / (sum(a) per t)
t < 'b' | t between 'A' and 'a' | least(t, 'b') | min(t) per n | row(id) per n by t desc | t like 'back\\\\%' | t not like '%\\_%'
"""
# `||` holds the separator: put these back together
OTHER = [e.replace("⟪⟫", "||").strip() for e in OTHER.strip().replace("||", "⟪⟫").replace("\n", "|").split("|")]
REFUSED = ["coalesce(none, n)", "nullif(n, 0)", "date_trunc('month', d)", "if(n > 0, a, b)", "last(n) per t", "first(n) per t", "cast(n)", "my_function(a)", "sum(id) per t + click.abs(duck.abs(n))"]

SOURCE = "days in 'Europe/Prague'\nsource raw.v { id int  a decimal  b decimal  f float  n int  none int or null  t text  u text or null  seen time  later time  d date }\n"
ROWS = [
    (1, "2.5", "1.25", 2.5, 3, None, "a", "a", "2026-03-28 23:30:00", "2026-03-29 02:10:05", "2026-03-29"),
    (2, "-2.5", "3", -2.5, -3, 4, "Žluť", None, "2026-10-24 22:30:00", "2026-10-25 01:30:00", "2026-10-25"),
    (3, "0.05", "0.3", 0.05, 0, None, " a b ", "", "2025-12-31 23:00:00", "2025-12-31 22:59:59", "2026-01-01"),
    (4, "1.45", "100", 1.45, 7, 0, "a", "b", "2026-02-28 12:00:00", "2026-03-01 12:00:00", "2026-02-28"),
    (5, "0", "0", 0.5, 1, 1, "back\\slash", "a", "2024-02-29 00:00:00", "2024-03-01 00:00:00", "2024-02-29"),
    (6, "1.5", "1", 1.5, 2, None, "a", None, "2026-03-29 00:59:59", "2026-03-29 01:00:01", "2026-03-29"),
    (7, "99999999.99", "0.01", 1e10, 5, -5, "Žluť", "a", "2026-06-15 21:59:59", "2026-06-16 22:00:00", "2026-06-15"),
    (8, "2.5", "0.4", 2.5, 2, 2, "a", "a", "2026-03-28 23:30:00", "2026-03-29 02:10:05", "2026-03-29"),  # as old as the first one
]


def table(engine):
    def one(v):
        if v is None: return "NULL"
        if not isinstance(v, str): return repr(v)
        if re.fullmatch(r"-?[0-9.]+", v): return v
        return "'" + (v.replace("\\", "\\\\") if engine == "click" else v).replace("'", "''") + "'"
    values = ", ".join("(" + ", ".join(one(v) for v in r) + ")" for r in ROWS)
    if engine == "duck": return f"CREATE SCHEMA raw; CREATE TABLE raw.v(id INT, a DECIMAL(18,2), b DECIMAL(18,2), f DOUBLE, n INT, \"none\" INT, t VARCHAR, u VARCHAR, seen TIMESTAMP, later TIMESTAMP, d DATE); INSERT INTO raw.v VALUES {values};\n"
    return f"CREATE DATABASE raw; CREATE TABLE raw.v(id Int32, a Decimal(18,2), b Decimal(18,2), f Float64, n Int32, \"none\" Nullable(Int32), t String, u Nullable(String), seen DateTime('UTC'), later DateTime('UTC'), d Date) ENGINE=Memory; INSERT INTO raw.v VALUES {values};\n"


def heresy(command, text, *flags):
    with tempfile.NamedTemporaryFile("w", suffix=".each", delete=False) as f: f.write(SOURCE + text)
    r = subprocess.run([HERESY, command, "--lenient", *flags, f.name], capture_output=True, text=True)
    os.unlink(f.name)
    return r.returncode, r.stdout


def run(engine, sql):
    if engine == "duck": cmd = [os.environ["DUCKDB"], "-no-agent", "-jsonlines"]
    else: cmd = [os.environ["CLICKHOUSE"], "local", "--multiquery", "--output-format", "JSONEachRow", "--output_format_json_quote_64bit_integers=0"]
    r = subprocess.run(cmd, input=table(engine) + sql, capture_output=True, text=True, env=os.environ | {"TZ": "UTC"})
    if r.returncode or not r.stdout.strip(): sys.exit(f"{engine} failed: {r.stderr[-900:]}")
    return [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]


def number(v):
    if isinstance(v, bool) or v is None: return v
    try: return D(str(v))
    except ArithmeticError: return v


def alike(x, y, around=None):
    """`around`: what is left of a float after a division is as exact as floats are, so nothing and nearly everything are neighbours"""
    x, y = number(x), number(y)
    if around and isinstance(x, D) and isinstance(y, D) and abs(abs(x - y) - around) <= D("1e-5"): return True
    if isinstance(x, bool) or isinstance(y, bool): x, y = (None if v is None else D(int(v)) for v in (x, y))
    if isinstance(x, D) and isinstance(y, D): return abs(x - y) <= D("1e-9") * max(1, abs(x), abs(y))
    return x == y


def in_python(text, row):
    names = dict(zip(("a", "b", "f", "n", "none"), (None if v is None else D(str(v)) for v in row[1:6])))
    half = lambda x, places: x.quantize(D(1).scaleb(-places), ROUND_HALF_UP)
    def floor(x): return D(int(x)) - (1 if x < int(x) else 0)
    text = re.sub(r"(?<![\w.'(])(\d+\.\d+)(?!')", r"D('\1')", text)
    try: return eval(text, {"D": D, "half": half, "floor": floor}, names)
    except ArithmeticError: return None  # by zero


KINDS = {"int": "INTEGER|BIGINT|U?Int[0-9]+", "decimal": r"Decimal\(.*\)|DECIMAL\(.*\)|INTEGER|BIGINT", "float": "DOUBLE|Float64", "text": "VARCHAR|String", "bool": "BOOLEAN|Bool|UInt8", "date": "DATE|Date|Date32", "time": "TIMESTAMP|DateTime.*"}
bad = []
arithmetic = [e if isinstance(e, tuple) else (e, e) for e in ARITHMETIC]
rows = [e for e, _ in arithmetic] + OTHER
with ThreadPoolExecutor(8) as pool:
    told = list(pool.map(lambda e: heresy("check", f"each v is one id in raw.v {{ value = {e} }}\ntable mart.v = id, value of each v\n"), rows + REFUSED))
bad += [f"refused: {e}: {out.splitlines()[0]}" for e, (code, out) in zip(rows, told) if code]
bad += [f"should be refused: {e}" for e, (code, _) in zip(REFUSED, told[len(rows):]) if not code]
if bad: sys.exit("\n".join(bad))

# a number over many rows: every group has one row, so it must say what the row says
deep = lambda e, name: re.sub(r"(?<![\w.])(a|b|f|n|none)(?![\w(])", lambda m: name.format(m[1]), e)
program = "each v is one id in raw.v {\n" + "".join(f"  v{i} = {e}\n" for i, e in enumerate(rows)) + "".join(f"  measure sum_{c} = sum({c})\n" for c in "abfn") + "  measure sum_none = max(none)\n}\n"
program += "table mart.rows = id, " + ", ".join(f"v{i}" for i in range(len(rows))) + " of each v\n"
program += "table mart.numbers = " + ", ".join(f"{deep(e, 'sum_{}')} as v{i}" for i, (e, _) in enumerate(arithmetic)) + " by id\n"
program += "table mart.groups = " + ", ".join(f"{deep(e, '(sum_{} per id)')} as v{i}" for i, (e, _) in enumerate(arithmetic)) + " by id\n"
code, out = heresy("check", program)
if code: sys.exit(out)
kinds = {tuple(l.split()[:2]): l.split()[2] for l in heresy("describe", program)[1].splitlines() if len(l.split()) > 2}
got = {}
for engine, flags in (("duck", []), ("click", ["--click"])):
    sql = ""
    for part in re.split(r"(?m)^-- ", heresy("sql", program, *flags)[1])[1:]:
        name, query = part.split("\n", 1)
        kind, cols = ("typeof" if engine == "duck" else "toTypeName"), [f"v{i}" for i in range(len(rows) if name == "mart.rows" else len(arithmetic))]
        table_ = name.replace(".", "_")
        query = query.strip().rstrip(";").replace("\nSETTINGS join_use_nulls = 1", "")
        sql += ("SET join_use_nulls = 1;\n" if engine == "click" else "") + f"CREATE TEMPORARY TABLE {table_} AS {query};\nSELECT '{name}' AS t, * FROM {table_} ORDER BY id;\nSELECT '{name}' AS types, {', '.join(f'{kind}({c}) AS {c}' for c in cols)} FROM {table_} LIMIT 1;\n"
    got[engine] = run(engine, sql)
for t in ("mart.rows", "mart.numbers", "mart.groups"):
    for i, e in enumerate(rows if t == "mart.rows" else [e for e, _ in arithmetic]):
        say = lambda what: bad.append(f"{t} `{e}`: {what}")
        column = {g: [r[f"v{i}"] for r in got[g] if r.get("t") == t] for g in got}
        assert all(len(c) == len(ROWS) for c in column.values()), (t, {g: len(c) for g, c in column.items()})
        for g in got:
            kind, ty = kinds[t, f"v{i}"], next(r[f"v{i}"] for r in got[g] if r.get("types") == t)
            if kind not in ("unknown", "null") and not re.fullmatch(KINDS[kind], re.sub(r"^Nullable\((.*)\)$", r"\1", ty)): say(f"is said to be {kind}, on {g} it is {ty}")
        around = D(m[1]) if (m := re.fullmatch(r"f % ([\d.]+)", e)) else None
        for row, x, y in zip(ROWS, column["duck"], column["click"]):
            if not alike(x, y, around): say(f"row {row[0]}: duck {x!r}, click {y!r}")
            elif i < len(arithmetic) and not alike(x, want := in_python(arithmetic[i][1], row), around): say(f"row {row[0]}: {x!r}, but it is {want}")
print("\n".join(bad[:40]))
print(f"{len(rows)} expressions on {len(ROWS)} rows, {len(arithmetic)} of them also as numbers and of groups, {len(REFUSED)} that must be refused: {len(bad)} faults")
sys.exit(bool(bad))
