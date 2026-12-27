"""Every test, several at a time: all.py [duck|click] [word in the name]      needs DUCKDB and CLICKHOUSE, the two command line programs"""
import os, pathlib, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent.parent
SHOP = {n: f"tests/shop/{n}.each" for n in ("raw", "shop", "more", "groups", "wide", "clock", "kids")}
shop = lambda *names: [SHOP[n] for n in ("raw", "shop", *names)]
TESTS = [("functions", ["functions.py"], {}), ("reference", ["reference.py"], {}), ("strict", ["strict.py"], {})]
for e in ("duck", "click"):
    n, k = (3, 6) if e == "duck" else (2, 4)
    TESTS += [(f"{e} attacks", ["attacks.py", e], {}), (f"{e} names", ["names.py", e], {}),
              (f"{e} guard", ["guard.py", e, "examples/strict/raw.each", "examples/strict/shop.each"], {}),
              (f"{e} crash", ["crash.py", e], {}),
              (f"{e} versions", ["versions.py", e, "1", "2"], {}),
              (f"{e} history clock", ["history.py", e, "900", str(n), str(k), *shop("more", "clock")], {}),
              (f"{e} history groups", ["history.py", e, "910", str(n), str(k), *shop("more", "groups", "wide")], {}),
              (f"{e} history kids", ["history.py", e, "940", str(n), str(k), *shop("kids")], {})]
    parts = {"cases": 1, "native": 1, "found": 1, "renamed": 2} if e == "duck" else {"cases": 4, "native": 3, "found": 2, "renamed": 4}
    TESTS += [(f"{e} {w} {i}", [f"{w}.py", e], {"PART": f"{i}/{n}", "CASES": "3"}) for w, n in parts.items() for i in range(1, n + 1)]
    TESTS += [(f"{e} same", ["same.py", e], {}), (f"{e} held", ["held.py", e], {}), (f"{e} commands", ["commands.py", e], {}), (f"{e} look", ["look.py", e], {}), (f"{e} faults", ["faults.py", e], {}), (f"{e} follows", ["follows.py", e, *(("2", "6") if e == "duck" else ("1", "5"))], {})]
TESTS += [("click history merging", ["history.py", "click", "950", "2", "4", *shop("more", "kids")], {"MERGING": "1"})]
# a test that cannot fail proves nothing: with a planted fault it must
TESTS += [(f"planted {p}", ["history.py", "duck", "960", "3", "6", *shop(*names)], {"PLANT": p}) for p, names in
          (("rows", ["more"]), ("partner", ["more"]), ("round", ["more"]), ("child", ["kids"]), ("pairs", ["more"]), ("clock", ["more", "clock"]))]
TESTS += [("planted follows", ["follows.py", "duck", "1", "5"], {"PLANT": "follows"}), ("planted text", ["native.py", "duck", "SQL"], {"PLANT": "text"}), ("planted crash", ["crash.py", "click", "nomark"], {})]
want = sys.argv[1:]


def one(t):
    name, cmd, env = t
    began = time.time()
    work = HERE / "target/work" / name.replace(" ", "_"); work.mkdir(parents=True, exist_ok=True)
    r = subprocess.run([sys.executable, HERE / "tests" / cmd[0], *cmd[1:]], cwd=HERE, capture_output=True, text=True, env={**os.environ, "WORK": str(work), **env})
    good = r.returncode == 0
    if name.startswith("planted"): good = not good and "panicked" not in r.stdout + r.stderr and "overflow" not in r.stdout + r.stderr       # found, not fallen over
    said = (r.stdout.strip().splitlines() or r.stderr.strip().splitlines() or ["nothing"])
    print(f"{'ok  ' if good else 'FAIL'} {name:24} {time.time() - began:5.0f} s  {said[-1][:150]}", flush=True)
    if not good: print("\n".join(said[-12:]), r.stderr[-800:], flush=True)
    return good


with ThreadPoolExecutor(int(os.environ.get("JOBS", "6"))) as pool:
    done = list(pool.map(one, [t for t in TESTS if all(w in t[0] for w in want)]))
print(f"{sum(done)} of {len(done)}"); sys.exit(not all(done))
