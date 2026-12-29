"""Finds public dbt projects on DuckDB and builds them, as projects.md says.

python projects.py search WORK          asks GitHub, writes WORK/list.json (needs `gh`, signed in)
python projects.py take WORK            clones and builds in a sandbox (needs `bwrap` and `dbt`), writes WORK/taken.jsonl
python projects.py check WORK HALF      runs `sin check` there on the projects of a half, `learn` or `measure`, writes WORK/HALF/*.json

SIN and DUCKDB can name the two programs.
"""
import collections
import concurrent.futures
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time

import yaml

WANTED, SIZE = 80, 300_000


def search(work):
    names = {}
    for page in range(1, 11):
        query = ["gh", "api", "-X", "GET", "search/code", "-f", "q=type: duckdb filename:profiles.yml", "-f", "per_page=100", "-f", f"page={page}"]
        for item in json.loads(subprocess.run(query, capture_output=True, check=True, text=True).stdout)["items"]:
            repo = item["repository"]
            if not repo["private"] and not repo["fork"]:
                names[repo["full_name"]] = item["path"]
        time.sleep(7)
    order = sorted(names, key=lambda name: hashlib.sha256(name.encode()).hexdigest())
    (work / "list.json").write_text(json.dumps({"date": time.strftime("%Y-%m-%d"), "repositories": order}, indent=1))
    print(len(order), "repositories")


def sandbox(folder, command, network=False, limit=180, tools={}):
    """Runs a command that sees the system read only, one folder for writing, and none of the user's files but for these programs."""
    tool = pathlib.Path(sys.prefix)
    python = pathlib.Path(sys.base_prefix).parent  # with the links to it that lie beside it
    show = [part for path in {tool, python} for part in ("--ro-bind", str(path), str(path))]
    show += [part for name, path in tools.items() for part in ("--ro-bind", os.path.realpath(path), f"/tmp/{name}")]
    words = [
        "bwrap", "--die-with-parent", "--new-session", "--unshare-all", *(["--share-net"] if network else []), "--clearenv",
        "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/home", "--tmpfs", "/root", "--tmpfs", "/tmp", "--tmpfs", "/run",
        "--ro-bind-try", "/run/systemd/resolve", "/run/systemd/resolve", *show, "--bind", str(folder), "/tmp/work", "--chdir", "/tmp/work",
        "--setenv", "HOME", "/tmp", "--setenv", "PATH", f"{tool}/bin:/usr/bin:/bin", "--setenv", "DO_NOT_TRACK", "1", "--setenv", "DBT_SEND_ANONYMOUS_USAGE_STATS", "false",
        *command,
    ]
    try:
        done = subprocess.run(words, capture_output=True, text=True, timeout=limit, stdin=subprocess.DEVNULL)
        return done.returncode, done.stdout + done.stderr
    except subprocess.TimeoutExpired:
        return 124, "took too long"


def plain(value):
    """A value from a profile without Jinja: `{{ env_var('X', 'dev.duckdb') }}` is its default."""
    text = re.sub(r"\{\{\s*env_var\(\s*['\"][^'\"]*['\"]\s*(?:,\s*['\"]([^'\"]*)['\"])?\s*\)[^}]*\}\}", lambda m: m[1] or "", str(value))
    return re.sub(r"\{\{.*?\}\}", "", text)


def load(path):
    try:
        return yaml.safe_load(path.read_text(errors="replace")) or {}
    except yaml.YAMLError:
        return {}


def find(repo):
    """The first dbt project in the repository whose profile is one for DuckDB: its folder and our profile for it."""
    skip = {"dbt_packages", "dbt_modules", "target", "node_modules", ".git", ".venv", "venv"}
    files = [p for p in repo.rglob("*.yml") if not skip & set(p.relative_to(repo).parts) and p.is_file() and not p.is_symlink()]
    profiles = {}
    for path in sorted(p for p in files if p.name == "profiles.yml"):
        for name, profile in load(path).items():
            outputs = profile.get("outputs") if isinstance(profile, dict) else None
            for target, output in (outputs or {}).items():
                if isinstance(output, dict) and output.get("type") == "duckdb":
                    usual = target == plain(profile.get("target"))
                    if name not in profiles or usual:
                        profiles[name] = (target, output)
    for path in sorted((p for p in files if p.name == "dbt_project.yml"), key=lambda p: (len(p.parts), str(p))):
        project = load(path)
        name = plain(project.get("profile") or "")
        if name in profiles:
            target, output = profiles[name]
            where = plain(output.get("path") or ":memory:").split("?")[0]
            file = pathlib.PurePosixPath(where.removeprefix("md:").strip(":") or "memory")
            known = [p for p in (path.parent / file, repo / file) if not file.is_absolute() and p.is_file()]
            place = os.path.relpath(known[0], path.parent) if known else (file.name if file.suffix else f"{file.name}.duckdb")
            ours = {"type": "duckdb", "path": place, "threads": 2, "schema": plain(output.get("schema") or "main") or "main"}
            return path.parent, project, {name: {"target": target, "outputs": {target: ours}}}
    return None, None, None


def digest(folder, project):
    """The models, without their layout."""
    found = {}
    for place in project.get("model-paths") or project.get("source-paths") or ["models"]:
        for path in (folder / place).rglob("*"):
            if path.suffix in (".sql", ".py") and path.is_file():
                found[str(path.relative_to(folder))] = hashlib.sha256(re.sub(r"\s+", " ", path.read_text(errors="replace")).strip().lower().encode()).hexdigest()[:16]
    return found


def build(work, name):
    """One repository: what became of it."""
    place = work / "repos" / name.replace("/", "__")
    out = {"repository": name}
    size = subprocess.run(["gh", "api", f"repos/{name}", "--jq", ".size"], capture_output=True, text=True).stdout.strip()
    if not size.isdigit() or int(size) > SIZE:
        return out | {"out": "gone" if not size.isdigit() else "too big"}
    if not place.exists():
        clone = ["git", "clone", "--quiet", "--depth", "1", f"https://github.com/{name}.git", str(place)]
        done = subprocess.run(clone, capture_output=True, text=True, env=os.environ | {"GIT_LFS_SKIP_SMUDGE": "1", "GIT_TERMINAL_PROMPT": "0"}, timeout=300)
        if done.returncode:
            return out | {"out": "cannot be cloned"}
    out["commit"] = subprocess.run(["git", "-C", str(place), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    folder, project, profile = find(place)
    if not folder:
        return out | {"out": "no project with a DuckDB profile"}
    models = digest(folder, project)
    out |= {"folder": str(folder.relative_to(place)), "digest": models}
    if any(path.endswith(".py") for path in models):
        return out | {"out": "Python models"}
    if len(models) < 3:
        return out | {"out": "fewer than three models"}
    # a path that leaves the project would lead nowhere in the sandbox, so the whole repository is mounted
    inside = pathlib.PurePosixPath("/tmp/work") / out["folder"]
    (place / ".sin").mkdir(exist_ok=True)
    (place / ".sin" / "profiles.yml").write_text(yaml.safe_dump(profile))
    for left in ("target", "dbt_packages", "dbt_modules"):
        shutil.rmtree(folder / left, ignore_errors=True)

    def dbt(*words, network=False):
        options = ["--profiles-dir", "/tmp/work/.sin", "--project-dir", str(inside)]
        script = 'cd "$1" && shift && exec dbt --no-version-check --log-path /tmp/logs "$@"'
        return sandbox(place, ["sh", "-c", script, "sh", str(inside), *words, *options], network=network)

    if any((folder / file).exists() for file in ("packages.yml", "dependencies.yml")):
        code, said = dbt("deps", network=True)
        if code:
            return out | {"out": "packages cannot be installed", "said": said[-400:]}
    code, said = dbt("build", "--exclude-resource-type", "test", "--exclude-resource-type", "unit_test", "--target-path", "target")
    results = folder / "target" / "run_results.json"
    if not results.exists():
        return out | {"out": "dbt cannot read it", "said": said[-600:]}
    done = {r["unique_id"]: r["status"] for r in json.loads(results.read_text())["results"]}
    built = sorted(n for n, status in done.items() if n.startswith("model.") and status == "success")
    out |= {"models": sum(n.startswith("model.") for n in done), "built": built}
    if len(built) < 3:
        why = [r["message"] for r in json.loads(results.read_text())["results"] if r["status"] == "error"]
        return out | {"out": "fewer than three models build", "said": (why or [said])[0][:400]}
    for words in (["docs", "generate", "--target-path", "target"], ["compile", "--full-refresh", "--target-path", "target/full"]):
        code, said = dbt(*words)
        if code:
            return out | {"out": f"dbt {words[0]} fails", "said": said[-400:]}
    return out


def take(work):
    order = json.loads((work / "list.json").read_text())["repositories"]
    (work / "repos").mkdir(exist_ok=True)
    known, taken, lines = set(), 0, []
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        jobs = [pool.submit(build, work, name) for name in order]
        # the answers are read in the order of the list, so the choice does not depend on who was faster
        for job, name in zip(jobs, order):
            try:
                out = job.result()
            except Exception as error:  # one repository must not spoil the others
                out = {"repository": name, "out": f"our script failed: {error!r}"[:300]}
            models = out.pop("digest", {})
            if "out" not in out and sum(d in known for d in models.values()) * 2 > len(models):
                out["out"] = "a copy of a project taken before"
            if "out" not in out:
                known |= set(models.values())
                out["half"] = ["learn", "measure"][taken % 2]
                taken += 1
            else:
                shutil.rmtree(work / "repos" / name.replace("/", "__"), ignore_errors=True)
            lines.append(json.dumps(out))
            (work / "taken.jsonl").write_text("\n".join(lines) + "\n")
            if taken == WANTED:
                [job.cancel() for job in jobs]
                break
    print(taken, "taken of", len(lines))


def check(work, half):
    """One project after the other, with the options that everybody has. What counts are the models that dbt has built."""
    tools = {name: os.environ.get(name.upper()) or shutil.which(name) for name in ("sin", "duckdb")}
    script = 'cd "$1" && DUCKDB=/tmp/duckdb /tmp/sin check --json > /tmp/work/.sin/check.json'
    (work / half).mkdir(exist_ok=True)
    total, reasons, slowest = collections.Counter(), collections.Counter(), (0, "")
    for row in map(json.loads, (work / "taken.jsonl").read_text().splitlines()):
        if row.get("half") != half:
            continue
        name = row["repository"].replace("/", "__")
        place, inside = work / "repos" / name, pathlib.PurePosixPath("/tmp/work") / row["folder"]
        began = time.monotonic()
        code, said = sandbox(place, ["sh", "-c", script, "sh", str(inside)], limit=7200, tools=tools)
        seconds = time.monotonic() - began
        answer = (place / ".sin" / "check.json").read_text()
        (work / half / f"{name}.json").write_text(answer)
        # `sin` reports on the models of the project, and not on those of its packages
        own = load(place / row["folder"] / "dbt_project.yml")["name"]
        built = {node.split(".", 2)[2] for node in row["built"] if node.split(".")[1] == own}
        if not answer.startswith("{"):
            total += collections.Counter(projects=1, built=len(built), unread=len(built), of_packages=len(row["built"]) - len(built))
            print(f"{row['repository']}: {len(built)} models, sin ends with {code}: {said.strip()[-300:]}", flush=True)
            continue
        found = json.loads(answer)
        done = [m for m in found["models"] if m["model"] in built]
        left = {m["model"]: m["why"] for m in found["not_checked"] if m["what"] is None and m["model"] in built}
        one = collections.Counter(built=len(built), of_packages=len(row["built"]) - len(built), checked=len(done), left=len(left))
        one += collections.Counter(databases=sum(m["databases"] for m in done))
        one += collections.Counter(incremental=sum(bool(m["runs"]) for m in done), wrong=found["wrong"], open=found["open"])
        total += one + collections.Counter(projects=1, seconds=round(seconds))
        reasons.update(re.sub(r"\d+|`[^`]*`|\"[^\"]*\"", "…", why.split("\n")[0])[:90] for why in left.values())
        slowest = max(slowest, (round(seconds), row["repository"]))
        print(f"{row['repository']}: {dict(one)} in {seconds:.0f} s", flush=True)
    print(dict(total), "slowest", slowest)
    print("\n".join(f"{n:4} not checked: {why}" for why, n in reasons.most_common()))


if __name__ == "__main__":
    place = pathlib.Path(sys.argv[2]).resolve()
    place.mkdir(parents=True, exist_ok=True)
    {"search": search, "take": take, "check": check}[sys.argv[1]](place, *sys.argv[3:])
