"""A refresh that is cut off behind any of its statements: the next one must repair everything.

crash.py <duck|click> [nomark]      `nomark` takes out what says that a run has not ended: then the test must fail
"""
import os, re, shutil, subprocess, sys, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

from stories import CLICK, DUCK, LANG, WORK, engine, rows, table

OLD = """days in 'UTC'
source raw.shops { id int  town text  opened date  stamp time  arrives by stamp }
source raw.sales { id int  shop_id int  day date  paid int  was_paid int  sort kind in ('a', 'b') or other  stamp time  arrives by stamp }
each shop is one id in raw.shops latest by stamp { measure shops = count() }
each sale is one id in raw.sales latest by stamp { -> shop(shop_id)  time day  counts when sort in ('a')  place = shop.town  measure total = sum(paid)  measure was_total = sum(was_paid) }
table mart.s = total, was_total by day
table mart.t = total, was_total as other_total by shop.id, shop.town
table mart.rows = id, place, paid of each sale
"""
# numbers change their names with each other, a column of the rows is called otherwise, and nothing else
NAMES = (OLD.replace("mart.s = total, was_total", "mart.s = was_total as total, total as was_total").replace("as other_total", "as other").replace("id, place, paid of", "id, place as town, paid of").replace("place = shop.town", "place = shop.town  pays = paid"))
# other rows count, a table is new, another one has gone, and a third one lies on the disk in another way
ANEW = (NAMES.replace("in ('a')", "in ('a', 'b')").replace("table mart.t = total, was_total as other by shop.id, shop.town\n", "table mart.fresh = shops by shop.opened\n")
        .replace("total as was_total by day", "total as was_total by day" + (' stored click"""ORDER BY day SETTINGS index_granularity = 1024"""' if engine == "click" else "")))
DATA = (table("shops", id="int", town="text", opened="date", stamp="time") + table("sales", id="int", shop_id="int", day="date", paid="int", was_paid="int", sort="text", stamp="time")
        + rows("shops", (1, "x", "2020-01-01", "2026-12-01"), (2, "y", "2020-02-01", "2026-12-01")) + rows("sales", *[(i, 1 + i % 2, f"2026-12-{1 + i % 9:02}", i, i * 2, "ab"[i % 2], "2026-12-10") for i in range(1, 30)]))
LATER = rows("shops", (2, "z", "2020-02-01", "2026-12-11")) + rows("sales", (3, 1, "2026-12-05", 100, 200, "a", "2026-12-11"), (40, 2, "2026-12-11", 7, 8, "b", "2026-12-11"))
HOME = WORK / f"crash_{engine}"; click = ["--click"] if engine == "click" else []


def sql(db, text, fine=True):
    cmd = [DUCK, "-no-agent", "-bail", "-jsonlines", str(db)] if engine == "duck" else [CLICK, "local", "--multiquery", "--output-format", "JSONEachRow", "--path", str(db)]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True)
    if fine and r.returncode: raise SystemExit("this did not run: " + r.stderr[:900])
    return r.stdout


def run(cmd, db, program, *flags): return subprocess.run([LANG, cmd, "--unsaid", *click, *flags, f"--db={db}", str(HOME / program)], capture_output=True, text=True)


def copy(a, b):
    shutil.copytree(a, b, symlinks=True) if a.is_dir() else shutil.copy2(a, b)
    return b


def cuts(program, tables):
    """The same change once as a whole, and once for each statement that leaves something behind: up to there, and then a refresh."""
    whole = copy(HOME / "before", HOME / f"{program}_whole"); r = run("refresh", whole, program, "--show")
    if r.returncode: raise SystemExit(r.stdout[-900:] + r.stderr[-900:])
    ask = "".join(f"select * from {t} order by 1;" for t in tables); want = sql(whole, ask)
    parts = [p + ";\n" for p in r.stdout[:r.stdout.rindex(";\n")].split(";\n")]
    head = [next((l for l in p.splitlines() if l.strip() and not l.startswith("--")), "") for p in parts]
    if "nomark" in sys.argv: parts = ["" if "'(run)'" in h else p for p, h in zip(parts, head)]
    writes = [i + 1 for i, h in enumerate(head) if not re.match(r"SELECT|BEGIN|CREATE TEMP", h)]

    def one(k):
        db = copy(HOME / "before", HOME / f"{program}_{k}"); sql(db, "".join(parts[:k]), fine=False)
        again, audit = run("refresh", db, program), run("audit", db, program)
        said = "" if again.returncode == audit.returncode == 0 else (again.stdout + again.stderr + audit.stdout)[-300:]
        said = said or ("" if sql(db, ask, fine=False) == want else "other numbers")
        shutil.rmtree(db) if db.is_dir() else os.remove(db)
        return said and f"  FAIL {program} behind `{head[k - 1][:90]}`: {' '.join(said.split())}"

    with ThreadPoolExecutor(4) as pool: return list(pool.map(one, [0, *writes]))


start = time.time()
shutil.rmtree(HOME, ignore_errors=True); HOME.mkdir(parents=True)
for name, text in (("old", OLD), ("names", NAMES), ("anew", ANEW)): (HOME / name).write_text(text)
sql(HOME / "before", ("create database if not exists raw;" if engine == "click" else "create schema raw;") + DATA)
if (r := run("refresh", HOME / "before", "old")).returncode: raise SystemExit(r.stdout[-900:] + r.stderr[-900:])
sql(HOME / "before", LATER)
said = cuts("names", ["mart.s", "mart.t", "mart.rows"]) + cuts("anew", ["mart.s", "mart.fresh", "mart.rows"])
bad = [s for s in said if s]
print("\n".join(bad[:9]))
print(f"{engine}{' without the mark' if 'nomark' in sys.argv else ''}: {len(said) - len(bad)} of {len(said)} runs that were cut off are repaired by the next one, {time.time() - start:.0f} s")
sys.exit(bool(bad))
