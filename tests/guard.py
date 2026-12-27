"""Every check the compiler derives must fire on the fault it is for, and stay silent on a clean load.

guard.py <duck|click> files...
"""
import os, shutil, subprocess, sys, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LANG = os.environ.get("HERESY", HERE + "/target/release/sin")
DUCK, CLICK = os.environ["DUCKDB"], os.environ["CLICKHOUSE"]
WORK = os.environ.get("WORK", HERE + "/target/guard")
engine, files = sys.argv[1], sys.argv[2:]


def sql(db, text):
    cmd = [DUCK, "-no-agent", "-bail", db] if engine == "duck" else [CLICK, "local", "--multiquery", "--path", db]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True)
    if r.returncode or "Error" in r.stderr:
        raise SystemExit("load failed: " + r.stderr[:800])


T = "2026-11-10 12:00"
order = lambda n, amount=100, status="paid", currency="'EUR'", updated=T, loaded=T: f"insert into raw.orders values ({n}, 1, '2026-11-09 10:00', {currency}, {amount}, '{status}', '{updated}', '{loaded}');"
line = lambda o, n, loaded=T: f"insert into raw.order_lines values ({o}, {n}, 1, 1, 10, 5, '{loaded}');"
HISTORY = "".join(order(100 + i, 50 + i, updated="2026-11-01 10:00", loaded="2026-11-05 13:00") for i in range(30)) + "insert into raw.rates values ('CZK', '2026-11-03', 0.04, '2026-11-05 13:00');"     # nothing waits for days
# fault, the load that carries it, words the report must contain; None = a clean load
CASES = [
    ("clean load", order(50) + line(50, 1), None),
    ("new status", order(50, status="returned"), "nobody has described"),
    ("currency without a value", order(50, currency="NULL"), "empty values"),
    ("two latest versions", order(50, 100) + order(50, 200), "claim to be the latest"),
    ("a line sent twice", order(50) + line(50, 1) + line(50, 1), "several rows for one line"),
    ("cents instead of euros", "".join(order(50 + i, 7000 + 100 * i) for i in range(4)), "did its unit change"),
    ("a line without an order", line(999, 1), "without its order"),
    ("a negative amount", order(50, -5), "less than nothing"),
    ("a row behind the watermark", order(50, loaded="2026-11-01 00:00"), "behind the newest"),
]


def case(c):
    name, load, words = c
    db = f"{WORK}/{engine}_{name.replace(' ', '_')}"
    shutil.rmtree(db, ignore_errors=True)
    if os.path.exists(db): os.remove(db)
    flags = [f"--db={db}"] + (["--click"] if engine == "click" else [])
    run = lambda cmd, *more: subprocess.run([LANG, cmd, "--unsaid", *more, *flags, *files], capture_output=True, text=True)
    sql(db, open(f"{HERE}/tests/seed_{engine}.sql").read() + HISTORY)
    first = run("refresh")
    if first.returncode: return name, "the base does not build: " + first.stdout[-600:] + first.stderr[-600:]
    if engine == "click": load = load.replace("NULL", "NULL")
    try:
        sql(db, load)
    except SystemExit as e:
        return name, f"the engine itself refuses the row ({str(e)[:80]}...)" if words else str(e)
    r = run("refresh")
    said = [l for l in r.stdout.splitlines() if l.startswith(("stopped", "note"))]
    if words is None:
        return name, "ok, silent" if not said and r.returncode == 0 else f"WRONG: {r.stdout}"
    if not any(words in l for l in said) or len(said) != 1:
        return name, f"WRONG: expected `{words}`, got {said} {r.stdout[-300:]}{r.stderr[-300:]}"
    stops = said[0].startswith("stopped")
    if stops != (r.returncode != 0): return name, "WRONG: exit code"
    if not stops:
        a = run("audit")
        if a.returncode: return name, "WRONG: after the note the tables differ from a full build " + a.stdout[-300:]
    return name, "ok, " + said[0]


os.makedirs(WORK, exist_ok=True)
t = time.time()
with ThreadPoolExecutor(4) as pool:
    results = list(pool.map(case, CASES))
for name, r in results: print(f"  {name:<28} {r}")
bad = sum("WRONG" in r or "does not build" in r for _, r in results)
print(f"{engine}: {len(results) - bad} of {len(results)} as expected, {time.time() - t:.0f} s")
sys.exit(bool(bad))
