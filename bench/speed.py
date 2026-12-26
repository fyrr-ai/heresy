#!/usr/bin/env python3
"""You change one line. How long until you know whether it is right?

    python3 bench/speed.py          adds the numbers of this machine to bench/results.json, for `sin` and for the `dbt` on the path

100 branches of the same shop are 900 models and 4,300 tests in dbt. They all read the same small tables, so the data costs almost nothing
and what is measured is the tool. The median of three runs counts.
"""
import json, os, pathlib, re, shutil, statistics, sys, tempfile, time
from run import DB, RESULTS, SHOP, fill, sh

BRANCHES = 100
NAMES = r"(?<![\w.'])(customer|rate|order|barrel|shelf|orders|revenue|exports|stock|average_order|price|volume)(?!\w)"


def grow(room):
    """The same shop, once for every branch: `stg_orders` becomes `stg_orders_7`, and `order` becomes `order_7`."""
    d = room / "dbt"; shutil.copytree(SHOP / "dbt", d); files = {f: f.read_text() for f in (d / "models").rglob("*.*")}
    for f in files: f.unlink()
    h = room / "heresy"; h.mkdir(); shutil.copy(SHOP / "heresy/raw.each", h); days, shop = (SHOP / "heresy/shop.each").read_text().split("\n", 1); (h / "days.each").write_text(days + "\n")
    shop = shop.replace("measure litres", "measure volume").replace("/ litres", "/ volume").replace(", litres by", ", volume by")
    for i in range(BRANCHES):
        for f, text in files.items():
            text = re.sub(r"ref\('(\w+)'\)", rf"ref('\1_{i}')", text)
            if f.suffix == ".yml":
                head, models = text.split("models:\n"); text = (head if i == 0 else "version: 2\n") + "models:\n" + re.sub(r"^  - name: (\w+)", rf"  - name: \1_{i}", models, flags=re.M)
            f.with_name(f"{f.stem}_{i}{f.suffix}").write_text(text)
        (h / f"shop_{i}.each").write_text(re.sub(r"mart\.(\w+)", rf"mart.\1_{i}", re.sub(NAMES, rf"\1_{i}", shop)))
    fill(d); fill(h); return d, h


def clock(room, command, before=lambda: None):
    took = []
    for _ in range(3):
        before(); start = time.perf_counter(); code, text = sh(command, room); took.append(time.perf_counter() - start)
        if code: raise SystemExit(f"`{command}` failed\n{text[-2000:]}")
    print(f"{command:45} {' '.join(f'{t:.2f}' for t in took)}", flush=True); return round(statistics.median(took), 2)


if __name__ == "__main__":
    base = pathlib.Path(tempfile.mkdtemp()); d, h = grow(base); line = d / f"models/intermediate/int_orders_{BRANCHES // 2}.sql"; other = h / f"shop_{BRANCHES // 2}.each"; print("load", os.getloadavg()[0])
    edit = lambda f: lambda text=f.read_text(): f.write_text(text + f"-- {time.time()}\n")
    speed = {"Heresy": {"all": clock(h, f"sin deploy *.each | duckdb -bail {DB}"), "one line": clock(h, "sin check *.each", edit(other))}}
    version = "dbt " + re.search(r"\d+\.\d+\.\d+", sh("dbt --version", d)[1])[0]; print(version)
    speed[version] = {"all": clock(d, "dbt build"), "one line": clock(d, f"dbt build --select {line.stem}+", edit(line))}
    done = json.loads((d / "target/run_results.json").read_text())["results"]; shutil.rmtree(base)
    old = json.loads(RESULTS.read_text()); RESULTS.write_text(json.dumps(old | {"speed": old.get("speed", {}) | speed}, indent=1) + "\n"); print(speed, len(done), "things built and tested for one line")
