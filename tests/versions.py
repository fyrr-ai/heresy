"""Definitions that change between loads: after every step each table equals a full build, and a rename computes nothing.  versions.py <duck|click> seeds..."""
import re, subprocess, sys, os, pathlib, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor
engine, lives = sys.argv[1], [int(s) for s in sys.argv[2:]]
HERE = pathlib.Path(__file__).parent.parent; EX = HERE / "tests/shop"; OUT = HERE / f"target/versions_{engine}"; OUT.mkdir(parents=True, exist_ok=True)
sys.argv = ["history.py", engine, "0", "0", "0"]; os.environ["WORK"] = str(OUT / "w"); src = (HERE / "tests/history.py").read_text().split("os.makedirs(WORK")[0]
exec(compile(src.replace("__file__", repr(str(HERE / "tests/history.py"))), "history", "exec")); os.makedirs(WORK, exist_ok=True)
base = {f: (EX / f"{f}.each").read_text() for f in ("raw", "shop", "more", "wide")}
STEPS = [("as it is", lambda t: t),
         ("renames money", lambda t: {**t, "shop": re.sub(r"\bmoney\b", "worth", t["shop"])}),
         ("renames a measure", lambda t: {k: re.sub(r"\brevenue\b", "sales", v) if k != "raw" else v for k, v in t.items()}),
         ("adds a value", lambda t: {**t, "shop": t["shop"].replace("  measure orders  = count()", "  big = amount > 5\n  measure orders  = count()\n  measure big_orders = count() where big") + "\ntable mart.big = big_orders by country\n"}),
         ("cancelled stop counting", lambda t: {**t, "shop": t["shop"].replace("  time day\n", "  time day\n  since 2026-10-22 counts when status in ('paid', 'shipped') not ('cancelled')\n", 1)}),
         ("another zone", lambda t: {**t, "shop": t["shop"].replace("'UTC'", "'Europe/Prague'")}),
         ("drops the value", lambda t: {**t, "shop": t["shop"].replace("  big = amount > 5\n", "").replace("\n  measure big_orders = count() where big", "").replace("\ntable mart.big = big_orders by country\n", "")})]
texts, t = [], base
for name, f in STEPS: t = f(t); texts.append((name, t))
for i, (_, t) in enumerate(texts):
    for k, v in t.items(): (OUT / f"{i}_{k}.each").write_text(v)


def life(seed):
    db = f"{WORK}/{engine}{seed}"; shutil.rmtree(db, ignore_errors=True); os.path.exists(db) and os.remove(db)
    sql(db, open(f"{HERE}/tests/seed_{engine}.sql").read().split("insert into")[0]); w = World(seed); out = []
    for i, (name, t) in enumerate(texts):
        files = [str(OUT / f"{i}_{k}.each") for k in t]
        for n in range(2):
            if n or i == 0: sql(db, w.step())
            flags = ["--db=" + db] + (["--click"] if engine == "click" else [])
            for c in ("refresh", "audit"):
                r = subprocess.run([LANG, c, "--accept", "--unsaid", *flags, *files], capture_output=True, text=True)
                if r.returncode: return f"seed {seed}, {name}, {c}: {r.stdout[-900:]}{r.stderr[-500:]}"
                if c == "refresh" and not n and i: out.append(f"{name}: computed {sum(int(x) for x in re.findall(r'computed +(\d+)', r.stdout))}")
    return out


t0 = time.time()
with ThreadPoolExecutor(3) as pool:
    bad = 0
    for s, r in zip(lives, pool.map(life, lives)): print("seed", s, r); bad += isinstance(r, str)
print(f"{engine}: {len(lives) - bad} of {len(lives)} lives right, {time.time() - t0:.0f} s"); sys.exit(bool(bad))
