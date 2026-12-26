#!/usr/bin/env python3
"""The same 20 mistakes in SQL, in dbt and in Heresy: who notices?

    python3 bench/run.py                    all three, into bench/results.json
    python3 bench/run.py --check SQL Heresy   only these, and nothing may have changed

Needs `sin`, `duckdb` and `dbt` on the path.
"""
import csv, json, os, pathlib, re, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from mistakes import MISTAKES

HERE = pathlib.Path(__file__).resolve().parent; SHOP, RESULTS, DB = HERE / "shop", HERE / "results.json", "slime.duckdb"
ENV = {k: os.environ[k] for k in ("PATH", "HOME", "TMPDIR", "LANG") if k in os.environ} | {"DBT_SEND_ANONYMOUS_USAGE_STATS": "false", "DO_NOT_TRACK": "1"}
MODELS = ["staging/stg_orders", "staging/stg_barrels", "staging/stg_customers", "staging/stg_rates", "staging/stg_stock", "intermediate/int_orders", "marts/daily", "marts/months", "marts/stock"]

# computed by hand from shop/data.sql
TRUTH = {name: [row.split(",") for row in rows.split()] for name, rows in {
    "daily": """day,country,orders,revenue,waiting,litres
                2026-10-30,CZ,1,100,0,250      2026-10-30,DE,1,90,0,200     2026-10-31,CZ,1,0,1,100   2026-10-31,unknown,1,40,0,80
                2026-11-02,CZ,1,10,0,1         2026-11-03,AT,1,1000,0,1000  2026-11-03,DE,1,160,0,400""",
    "months": "month,exports,average_order,price  2026-10-01,3,NULL,NULL  2026-11-01,2,390,0.83512",
    "stock": "month,goo,stock  2026-10-01,ooze,300  2026-10-01,slime,700  2026-11-01,ooze,100  2026-11-01,slime,500"}.items()}


def sh(command, room, stdin=None):
    r = subprocess.run(["bash", "-c", "set -o pipefail; " + command], cwd=room, env=ENV, input=stdin, capture_output=True, text=True)
    return r.returncode, re.sub(r"\x1b\[[0-9;]*m", "", r.stdout + r.stderr)


def number(x):
    try: return round(float(x), 5)
    except ValueError: return x


def right(room):
    """Are all three reports as they should be?"""
    for name, want in TRUTH.items():
        code, text = sh(f"duckdb -csv {DB} 'from mart.{name} order by all'", room)
        if code or [[number(c) for c in r] for r in csv.reader(text.splitlines())] != [[number(c) for c in r] for r in want]: return False
    return True


def fill(room):
    """The database, in a format that older versions of DuckDB can read as well: dbt brings its own."""
    code, text = sh("duckdb -bail", room, f"attach '{DB}' as db (storage_version 'v1.0.0'); use db;\n" + (SHOP / "data.sql").read_text())
    if code: raise SystemExit(text)


# --- the three of them: build everything, and give back what they have to say ------------------------------------------

def sql(room):
    """The models of dbt as one script. There is no other SQL here."""
    script = "create schema if not exists mart;\n"
    for m in MODELS:
        text = re.sub(r"\{\{ ref\('(\w+)'\) \}\}", r"mart.\1", (room / "models" / f"{m}.sql").read_text())
        script += f"create or replace table mart.{m.split('/')[1]} as\n" + re.sub(r"\{\{ source\('(\w+)', '(\w+)'\) \}\}", r"\1.\2", text) + ";\n"
    code, text = sh(f"duckdb -bail {DB}", room, script)
    return code and text


def dbt(room):
    code, text = sh("dbt build", room)
    failed = [x["unique_id"].split(".")[2] for x in json.loads((room / "target/run_results.json").read_text())["results"] if x["status"] in ("fail", "error", "warn")]
    if code and not failed: raise SystemExit(text)
    return code and "test " + min(failed, key=len)


def heresy(room):
    code, text = sh("sin check *.each", room)
    if code: return "compiler " + "; ".join(dict.fromkeys(l for l in text.splitlines() if l.startswith("error")))
    code, text = sh(f"sin deploy *.each | duckdb -bail {DB}", room)
    return code and "source " + next(l for l in text.splitlines() if "Error" in l).split("Error: ")[1]


TOOLS = {"SQL": (sql, "dbt"), "dbt": (dbt, "dbt"), "Heresy": (heresy, "heresy")}


def one(job):
    """First all is well. Then the mistake happens and everything is built again. Does anybody say a word?"""
    tool, mistake = job; build, folder = TOOLS[tool]
    room = pathlib.Path(tempfile.mkdtemp()) / "shop"; shutil.copytree(SHOP / folder, room, ignore=shutil.ignore_patterns("target", "logs", "*.duckdb*")); fill(room)
    said = build(room)
    if said or not right(room): raise SystemExit(f"{tool} is wrong before anything has happened: {said}")
    if mistake:
        name, _, edits, own = mistake
        if own is None: sh(f"duckdb -bail {DB}", room, edits)
        for file, old, new in () if own is None else edits if folder == "dbt" else [("shop.each", *e) for e in own]:
            file = room / ("models" if folder == "dbt" else "") / file; text = file.read_text()
            if text.count(old) != 1: raise SystemExit(f"{name}: {file.name} has not exactly one {old!r}")
            file.write_text(text.replace(old, new))
        said = build(room)
        if not said and right(room): raise SystemExit(f"{name}: {tool} is right in spite of the mistake")
    shutil.rmtree(room.parent)
    return said or None


def main():
    check = "--check" in sys.argv; tools = [a for a in sys.argv[1:] if a in TOOLS] or list(TOOLS)
    jobs = [(t, m) for m in [None, *MISTAKES] for t in tools]
    with ThreadPoolExecutor(6) as pool: said = dict(zip([(t, m and m[0]) for t, m in jobs], pool.map(one, jobs)))
    old = json.loads(RESULTS.read_text()) if RESULTS.exists() else {}
    new = [{"name": n, "what": w} | {t: said[t, n] for t in tools} for n, w, *_ in MISTAKES]
    for r in new: print(f"{r['name']:14}", " ".join(f"{t}: {(r[t] or '-')[:60]:62}" for t in tools))
    print(*(f"{t} {sum(bool(r[t]) for r in new)}" for t in tools), "of", len(new))
    if check: sys.exit([[bool(r[t]) for t in tools] for r in new] != [[bool(r[t]) for t in tools] for r in old["mistakes"]] and "that is not what bench/results.json says")
    RESULTS.write_text(json.dumps(old | {"mistakes": new}, indent=1) + "\n")


if __name__ == "__main__": main()
