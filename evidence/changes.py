"""Changes one model of a public project, and asks two parties what that moves: dbt, on the data of the project, and `sin check --against`,
which sees no data at all. The tests of the project are asked whether they notice it. RULES.md says what is counted.

python changes.py WORK HALF OUT [NAME...]     needs what projects.py has left in WORK, `sin` in SIN and `duckdb` in DUCKDB

An edit is one of EDITS at one place in the SQL of one model. The places are put in an order that nobody chose (a hash), and the first ones that
dbt can build are taken. If the history of the project has commits that change models, those are tried as well: the SQL of models that were there
before, without the macros, settings, seeds and new files of the same commit.
"""
import concurrent.futures
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import projects
import yaml

EACH, TRIES = 3, 9
SALT = os.environ.get("SALT", "")  # another one gives other edits
EDITS = [
    (r"\bleft join\b", "inner join"), (r"\binner join\b", "left join"), (r"(?<!left )(?<!inner )(?<!cross )(?<!full )(?<!right )(?<!outer )\bjoin\b", "left join"),
    (r"\bsum\(", "max("), (r"\bmax\(", "min("), (r"\bmin\(", "max("), (r"\bavg\(", "max("), (r"\bcount\(distinct ", "count("), (r"\bcount\((?!distinct|\*)", "count(distinct "),
    (r" >= ", " > "), (r" > ", " >= "), (r" <= ", " < "), (r" < ", " <= "), (r" != | <> ", " = "), (r" \+ ", " - "), (r" - ", " + "), (r"(?<!select) \* (?!from\b|exclude\b|replace\b)", " + "), (r" / ", " * "),
    (r"\band\b", "or"), (r"\bis not null\b", "is null"), (r"\bis null\b", "is not null"), (r"\bunion all\b", "union"), (r"\bselect distinct\b", "select"),
    (r"\bdesc\b", "asc"), (r"(?<![\w.'-])(\d+)(?![\w.'-])", lambda m: str(int(m[1]) + 1)),
]
PRINT = r'''
import json, sys, duckdb
manifest = json.load(open("target/manifest.json"))
base = duckdb.connect(sys.argv[1], read_only=True)
out = {}
for node in manifest["nodes"].values():
    if node["resource_type"] != "model" or node["config"]["materialized"] == "ephemeral":
        continue
    table = node["relation_name"]
    try:
        columns = [(c[0], c[1]) for c in base.execute(f"describe {table}").fetchall()]
        def cell(name, kind):
            if kind in ("DOUBLE", "FLOAT"):  # sums in another order differ in the last digits
                return f"""printf('%.9g', "{name}")"""
            if kind.startswith("DECIMAL"):  # 5.00 is 5
                return f"""regexp_replace("{name}"::varchar, '[.]?0*$', '')""" if "," in kind and not kind.endswith(",0)") else f'"{name}"::varchar'
            return f'"{name}"::varchar' if kind.endswith("INT") or kind == "INTEGER" else f'"{name}"'
        cells = [cell(*c) for c in columns]
        each = ", ".join(f"sum(hash({c}))::varchar" for c in cells)
        row = base.execute(f"select count(*), sum(hash({', '.join(cells)}))::varchar, {each} from {table}").fetchone()
        out[node["name"]] = {"rows": row[0], "all": row[1], "columns": {c[0].lower(): h for c, h in zip(columns, row[2:])}}
    except duckdb.Error as error:
        out[node["name"]] = {"error": str(error)[:200]}
print("PRINTS " + json.dumps(out))
'''
REPLAY = r'''
import json, pathlib, sys, tempfile
sys.path.insert(0, "/tmp/tests")
import replay
day, tables, shown = json.loads(sys.argv[2])
with tempfile.TemporaryDirectory() as room:
    copies = replay.Copies(pathlib.Path(sys.argv[1]), room)
    copies.add(0, shown["table"], tables)
    copies.write([day])
    copies.fill({0: tables})
    copies.dbt("build", "--exclude-resource-type", "test")
    print("BUILT " + json.dumps(copies.compare({0: shown}).get(0)))
'''


def database(place):
    profile = projects.load(place / ".sin" / "profiles.yml")
    (only,) = profile.values()
    return only["outputs"][only["target"]]["path"]


class Place:
    """A copy of a repository with one dbt project in it."""

    def __init__(self, root, folder, built):
        self.root, self.folder, self.built = root, folder, built
        self.project = root / folder

    def copy(self, root):
        """With one thread DuckDB adds up in the same order each time, so the last digits do not differ by luck."""
        shutil.copytree(self.root, root, symlinks=True)
        profile = projects.load(root / ".sin" / "profiles.yml")
        for output in (o for p in profile.values() for o in p["outputs"].values()):
            output["settings"] = {"threads": 1}
        (root / ".sin" / "profiles.yml").write_text(yaml.safe_dump(profile))
        return Place(root, self.folder, self.built)

    def behind(self, models):
        """These models and all that read them, by name."""
        manifest = json.loads((self.project / "target" / "manifest.json").read_text())
        found, more = set(), [n["unique_id"] for n in manifest["nodes"].values() if n["resource_type"] == "model" and n["name"] in models]
        while more:
            one = more.pop()
            if one not in found:
                found.add(one)
                more += [c for c in manifest["child_map"].get(one, []) if c.startswith("model.")]
        return {manifest["nodes"][n]["name"] for n in found}

    def dbt(self, *words):
        inside = pathlib.PurePosixPath("/tmp/work") / self.folder
        script = 'cd "$1" && shift && exec dbt --no-version-check --log-path /tmp/logs "$@"'
        return projects.sandbox(self.root, ["sh", "-c", script, "sh", str(inside), *words, "--profiles-dir", "/tmp/work/.sin", "--project-dir", str(inside)])

    def prints(self):
        """What is in the tables: a number for each column and for the rows as a whole."""
        inside = pathlib.PurePosixPath("/tmp/work") / self.folder
        code, said = projects.sandbox(self.root, ["sh", "-c", 'cd "$1" && exec python -I -c "$2" "$3"', "sh", str(inside), PRINT, database(self.root)])
        found = [line for line in said.splitlines() if line.startswith("PRINTS ")]
        return json.loads(found[0][7:]) if found else {}

    def builds(self, day, tables, shown):
        """Does dbt make this table out of these rows? If not, what it makes."""
        inside = pathlib.PurePosixPath("/tmp/work") / self.folder
        tests = pathlib.Path(__file__).resolve().parent.parent / "tests"
        code, said = projects.sandbox(self.root, ["python", "-I", "-c", REPLAY, str(inside), json.dumps([day, tables, shown])], tools={"tests": tests})
        found = [line for line in said.splitlines() if line.startswith("BUILT ")]
        return json.loads(found[0][6:]) if found else said[-300:]

    def rebuild(self, models):
        """Builds these models and everything behind them, and describes the project as the README says."""
        nodes = json.loads((self.project / "target" / "manifest.json").read_text())["nodes"].values()
        never = [n["name"] for n in nodes if n["resource_type"] == "model" and n["name"] not in self.built]  # not before the change either
        run = ["run", "--full-refresh", "--select", *[f"{m}+" for m in models], *(["--exclude", *never] if never else [])]
        for words in (run, ["docs", "generate"], ["compile", "--full-refresh", "--target-path", "target/full"]):
            code, said = self.dbt(*words)
            if code:
                return " ".join(line.strip() for line in said.splitlines() if "Error" in line)[:300] or said[-300:]
        return None

    def tests(self, models):
        """How the tests on these models and on everything behind them end. They get a folder of their own, so `sin` reads the same with and without them."""
        self.dbt("test", "--select", *[f"{m}+" for m in models], "--target-path", "target/tests")
        results = self.project / "target" / "tests" / "run_results.json"
        return {r["unique_id"]: r["status"] for r in json.loads(results.read_text())["results"]} if results.exists() else {}


def differs(a, b):
    """The columns that are not the same in both, and whether the rows are."""
    if "error" in a or "error" in b:
        return None
    columns = sorted(c for c in {*a["columns"], *b["columns"]} if a["columns"].get(c) != b["columns"].get(c))
    return {"columns": columns, "rows": a["rows"] != b["rows"]} if columns or a["all"] != b["all"] else {}


def sin(before, after):
    words = [
        "bwrap", "--die-with-parent", "--unshare-all", "--clearenv", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/home", "--tmpfs", "/tmp", "--tmpfs", "/run",
        "--ro-bind", os.environ["SIN"], "/tmp/sin", "--ro-bind", os.path.realpath(os.environ["DUCKDB"]), "/tmp/duckdb", "--ro-bind", str(after.root), "/tmp/work",
        "--ro-bind", str(before.project / "target"), "/tmp/before", "--setenv", "DUCKDB", "/tmp/duckdb", "--setenv", "HOME", "/tmp",
        "--chdir", str(pathlib.PurePosixPath("/tmp/work") / after.folder), "/tmp/sin", "check", "--against", "/tmp/before", "--jobs", "3", "--json", "--samples", "1",
    ]
    done = subprocess.run(words, capture_output=True, text=True, timeout=600, stdin=subprocess.DEVNULL)
    return json.loads(done.stdout) if done.stdout.startswith("{") else {"error": done.stderr[-300:]}


def judge(before, files, room):
    """What a change moves: on the data of the project, and what `sin` says."""
    after = before.copy(room / "after")
    for path, text in files.items():
        (after.project / path).write_text(text)
    models = [pathlib.PurePosixPath(path).stem for path in files]
    if said := after.rebuild(models):
        return {"out": "dbt does not build it", "said": said}
    new = after.prints()
    # the same without the change; what differs from the first run even so says nothing
    again = before.copy(room / "again")
    again.rebuild(models)
    first, old = before.prints(), again.prints()
    there = [m for m in after.behind(models) if m in old and m in new and m in first]
    moved = {m: differs(old[m], new[m]) for m in there if differs(first[m], old[m]) == {}}
    said = sin(before, after)
    if "error" in said:
        return {"out": "sin fails", "said": said["error"]}
    found = {m["model"]: m for m in said["models"]}
    whys = {n["model"]: n["why"] for n in said["not_checked"]}
    out = {}
    for model, real in moved.items():
        report, why = found.get(model), None
        if report is None:
            what, why = ("not checked", whys[model][:200]) if model in whys else ("untouched", None)
        elif not report["moved"]:
            what, why = "not checked", next((n["why"][:200] for n in report["not_checked"] if n["about"].startswith("gives the same")), None)
        elif report["moved"]["columns"] or report["moved"]["rows"]:
            what = {k: report["moved"][k] for k in ("columns", "rows", "traced")}
            if real == {}:
                # the rows for it are not there today: dbt has to make both tables out of those that `sin` shows
                shown = next(c["example"] for c in report["claims"] if c["about"].startswith("gives the same rows as") and c["example"])
                sides = (after, shown["result"]), (before, shown["other"])
                what["dbt"] = [place.builds(report["samples"]["day"], shown["tables"], side | {"table": model}) for place, side in sides]
        elif any(c["about"] == "gives the same rows as before" and c["level"] != "note" for c in report["claims"]):
            what = {"columns": [], "rows": False}
        else:
            # it may say of the changed line that it made no difference, or that dbt does not get to this model any more
            moved = report["moved"]
            what = "names the line" if moved["no_difference"] else "a test stops dbt" if moved["stopped_by"] else "the same"
        if real is not None:
            out[model] = {"real": real, "sin": what} | ({"why": why} if why else {})
    # a test that does not pass without the change says nothing about it
    now, passed = after.tests(models), [test for test, status in again.tests(models).items() if status == "pass"]
    noticed = [test for test in passed if now.get(test) in ("fail", "error", "warn")]
    return {"models": out, "seconds": said["seconds"], "tests": {"in_reach": len(passed), "noticed": sorted(noticed)}}


def sources(folder, project):
    for place in project.get("model-paths") or ["models"]:
        yield from sorted((folder / place).rglob("*.sql"))


def names(built):
    return {b.split(".")[-1] for b in built}


def edits(folder, project, built):
    """All edits of all models, in an order that only depends on a hash."""
    found = []
    for path in sources(folder, project):
        if path.stem not in built:
            continue
        text = path.read_text(errors="replace")
        # not in a comment, and not in the settings
        hidden = [m.span() for m in re.finditer(r"--[^\n]*|/\*.*?\*/|\{\{\s*config\(.*?\)\s*\}\}|\{%.*?%\}|\{#.*?#\}", text, re.S)]
        for i, (old, new) in enumerate(EDITS):
            for m in re.finditer(old, text, re.I):
                if not any(a <= m.start() < b for a, b in hidden):
                    put = new(m) if callable(new) else new
                    name = str(path.relative_to(folder))
                    line = text.count("\n", 0, m.start()) + 1
                    found.append((hashlib.sha256(f"{SALT}{name} {i} {m.start()}".encode()).hexdigest(), name, text[: m.start()] + put + text[m.end() :], f"{name}:{line} `{m[0].strip()}` -> `{put.strip()}`"))
    return sorted(found)


def planted(row, repo, room):
    before = Place(repo, row["folder"], names(row["built"]))
    done, seen = 0, set()
    for n, (_, name, text, what) in enumerate(edits(before.project, projects.load(before.project / "dbt_project.yml"), before.built)):
        if done == EACH or len(seen) == TRIES:
            break
        if name in seen:
            continue
        seen.add(name)
        place = room / str(n)
        place.mkdir()
        out = judge(before, {name: text}, place)
        shutil.rmtree(place, ignore_errors=True)
        done += "models" in out
        yield {"repository": row["repository"], "change": what, **out}


def committed(row, work, room):
    """The commits of the project itself that change models which were there before."""
    history = work / "history" / row["repository"].replace("/", "__")
    env = os.environ | {"GIT_LFS_SKIP_SMUDGE": "1", "GIT_TERMINAL_PROMPT": "0"}
    git = lambda *words: subprocess.run(["git", "-c", "core.hooksPath=/dev/null", "-C", str(history), *words], capture_output=True, text=True, env=env, timeout=600, errors="replace").stdout
    if not history.exists():
        history.parent.mkdir(exist_ok=True)
        subprocess.run(["git", "clone", "--quiet", "--filter=blob:none", "--no-checkout", f"https://github.com/{row['repository']}.git", str(history)], env=env, capture_output=True, timeout=600)
    folder = "" if row["folder"] == "." else row["folder"] + "/"
    commits, now = [], []
    for line in git("log", "--no-merges", "--format=@%H", "--name-status", row["commit"], "--", f"{folder}models").splitlines():
        if line.startswith("@"):
            now = []
            commits.append((line[1:], now))
        elif line.startswith("M") and line.endswith(".sql"):
            now.append(line.split("\t")[1])
    done = 0
    for commit, files in [c for c in commits if c[1]][:TRIES]:
        if done == EACH:
            break
        place = room / commit[:12]
        (place / "repos").mkdir(parents=True)
        what = {"repository": row["repository"], "change": commit}
        root = place / "repos" / row["repository"].replace("/", "__")
        git("worktree", "add", "--quiet", "--detach", str(root), f"{commit}^")
        if not root.exists():
            yield what | {"out": "cannot be checked out"}
            continue
        built = projects.build(place, row["repository"])
        if "out" in built or built["folder"] != row["folder"]:
            yield what | {"out": "the version before cannot be built", "said": built.get("said", built.get("out", "it lies elsewhere"))[-300:]}
        else:
            before = Place(root, row["folder"], names(built["built"]))
            texts = {f.removeprefix(folder): git("show", f"{commit}:{f}") for f in files if pathlib.PurePosixPath(f).stem in before.built}
            out = judge(before, texts, place) if texts else {"out": "it changes no model that is built"}
            done += "models" in out
            yield what | {"files": len(texts)} | out
        shutil.rmtree(place, ignore_errors=True)
        git("worktree", "prune")


def main(work, half, out, wanted):
    rows = [json.loads(line) for line in (work / "taken.jsonl").read_text().splitlines()]
    rows = [r for r in rows if r.get("half") == half and "out" not in r and (not wanted or any(n in r["repository"] for n in wanted))]
    out.parent.mkdir(parents=True, exist_ok=True)

    def one(row):
        found = []
        with tempfile.TemporaryDirectory(dir=os.environ.get("ROOM", work)) as room:
            repo = work / "repos" / row["repository"].replace("/", "__")
            for kind, make in (("edit", lambda: planted(row, repo, pathlib.Path(room) / "edit")), ("commit", lambda: committed(row, work, pathlib.Path(room) / "commit"))):
                (pathlib.Path(room) / kind).mkdir()
                try:
                    for result in make():
                        found.append({"kind": kind, **result})
                        print(json.dumps(found[-1])[:400], flush=True)
                except Exception as error:  # one project must not spoil the others
                    found.append({"kind": kind, "repository": row["repository"], "out": f"our script failed: {error!r}"[:300]})
                    print(json.dumps(found[-1]), flush=True)
        return found

    with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("POOL", "4"))) as pool:
        done = [result for results in pool.map(one, rows) for result in results]
    out.write_text("".join(json.dumps(d) + "\n" for d in done))
    print(summary(done))


def verdict(models):
    """What `sin` says about one change that moved something: the best that it says about a table that moved."""
    said = [m["sin"] if isinstance(m["sin"], str) else "shown" for m in models.values() if m["real"]]
    named = any(m["sin"] == "names the line" for m in models.values())
    return "shown" if "shown" in said else "names the line" if named else "not checked" if "not checked" in said else "silent"


def summary(done):
    count = {}
    for d in done:
        keys = [(d["kind"], d.get("out", "compared"))]
        for model in d.get("models", {}).values():
            said = model["sin"] if isinstance(model["sin"], str) else "shown"
            keys.append((d["kind"], "table", "moved" if model["real"] else "did not move", said))
            if said == "shown" and "dbt" in model["sin"]:
                keys.append((*keys[-1], "dbt makes both tables" if model["sin"]["dbt"] == [None, None] else "dbt disagrees"))
        if any(m["real"] for m in d.get("models", {}).values()):
            keys.append((d["kind"], "change that moved something", verdict(d["models"])))
            who = {(True, True): "both", (True, False): "only sin", (False, True): "only the tests", (False, False): "neither"}
            keys.append((d["kind"], "change that moved something", "seen by", who[verdict(d["models"]) == "shown", bool(d["tests"]["noticed"])]))
            if d["tests"]["in_reach"]:
                keys.append((*keys[-1][:2], "with a test in reach", *keys[-1][2:]))
        for key in keys:
            count[key] = count.get(key, 0) + 1
    return "\n".join(f"{' / '.join(k)}: {n}" for k, n in sorted(count.items()))


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]).resolve(), sys.argv[2], pathlib.Path(sys.argv[3]).resolve(), sys.argv[4:])
