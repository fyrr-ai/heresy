"""What the files of stories share. A story is a program and steps: load rows, refresh, look at a table.
After every refresh that is not expected to stop, each table must equal a build from nothing.

A step is one of
  ("load", sql)              rows for the sources
  ("refresh", words, flags)  must not stop; the words must be printed (None: whatever)
  ("stops", words)           must stop and say so; several words in a tuple
  ("accept", words)          a refresh with --accept
  ("still", None)            a refresh that computes nothing
  ("see", question, rows)    these rows are in the tables
  ("alike", question, other) both questions give the same rows, and some
  ("refused", rule)          `check` says no, by this rule
  ("says", command, words)   a command prints these words
  ("differs", words)         `audit` finds a difference
  ("lies", None)             a refresh whose result is known to be wrong: something was promised that is not true
  ("program", n)             from now on the n-th program holds
"""
import json, os, pathlib, shutil, subprocess, sys, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent.parent
LANG = os.environ.get("HERESY", str(HERE / "target/release/sin"))
DUCK, CLICK = os.environ["DUCKDB"], os.environ["CLICKHOUSE"]
WORK = pathlib.Path(os.environ.get("WORK", HERE / "target/cases"))
engine, want = sys.argv[1], sys.argv[2:]
TYPES = {"int": ("BIGINT", "Int64"), "text": ("VARCHAR", "String"), "date": ("DATE", "Date32"), "time": ("TIMESTAMP", "DateTime64(3, 'UTC')"), "dec": ("DECIMAL(18,2)", "Decimal(18,2)"), "bool": ("BOOLEAN", "Bool")}


def table(name, /, order="tuple()", kind="MergeTree", **cols):
    """`email="text?"` may be missing; `tags="=Array(String)"` is a type of the engine."""
    i = engine == "click"
    def ty(t): return t[1:] if t[0] == "=" else ("Nullable(%s)" if i and t.endswith("?") else "%s") % TYPES[t.rstrip("?")][i]
    return f"create table raw.{name}(" + ", ".join(f"{c} {ty(t)}" for c, t in cols.items()) + ")" + (f" engine = {kind} order by {order}" if i else "") + ";\n"


def rows(name, *values): return f"insert into raw.{name} values " + ", ".join("(" + ", ".join("NULL" if v is None else repr(v) for v in r) + ")" for r in values) + ";\n"


STORIES = {}
def story(name, program, *steps, on=("duck", "click"), old=False, asks=False):
    """`old`: a program from before the strict rules. `asks`: also the questions about reasons and unread columns, and the first look at a table."""
    if engine in on: STORIES[name] = (program if isinstance(program, list) else [program], steps, ["--lenient"] if old else [] if asks else ["--unsaid"])


def sql(db, text):
    cmd = [DUCK, "-no-agent", "-bail", "-jsonlines", db] if engine == "duck" else [CLICK, "local", "--multiquery", "--output_format_json_quote_64bit_integers", "0", "--output-format", "JSONEachRow", "--path", db]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True)
    if r.returncode or "Error" in r.stderr: raise SystemExit("this did not run: " + r.stderr[:800] + text)
    return [list(json.loads(l).values()) for l in r.stdout.splitlines()]


def alike(got, want):
    one = lambda a, b: a == b or (isinstance(a, (int, float)) and isinstance(b, (int, float)) and abs(a - b) < 1e-9)
    return len(got) == len(want) and all(len(a) == len(b) and all(map(one, a, b)) for a, b in zip(got, want))


TWO = ("same", "review", "plan")  # commands about an old and a new program

def play(name):
    programs, steps, old = STORIES[name]
    work = WORK / (engine + "_" + "".join(c if c.isalnum() else "_" for c in name)); shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    db, now, said = str(work / "db"), 0, ""
    for i, p in enumerate(programs): (work / f"{i}.each").write_text(p)
    click = ["--click"] if engine == "click" else []
    def run(command, *more, files=None):
        r = subprocess.run([LANG, command, *more, *([] if command in TWO else ["--db=" + db]), *click, *old, *(files or [str(work / f"{now}.each")])], capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr
    sql(db, "create database if not exists raw;" if engine == "click" else "create schema raw;")
    for n, (what, *args) in enumerate(steps, 1):
        at = f"step {n} ({what})"
        if what == "program": now = args[0]
        elif what == "load": sql(db, args[0])
        elif what == "refused":
            _, said = run("check")
            if f"[{args[0]}]" not in said and f"error: {args[0]}" not in said: return f"{at}: expected [{args[0]}], got: {said[-600:]}"
        elif what in ("refresh", "stops", "accept", "still"):
            code, said = run("refresh", *(["--accept"] if what == "accept" else []), *args[1:])
            words = [args[0]] if isinstance(args[0], str) else args[0] or []
            if (code != 0) != (what == "stops") or any(w not in said for w in words): return f"{at}: expected {args[0] or 'no stop'}, got: {said[-900:]}"
            if what == "still" and "computed" in said: return f"{at}: expected nothing to do, got: {said[-700:]}"
            if what != "stops":
                code, audit = run("audit")
                if code: return f"{at}: not equal to a full build: {audit[:800]}"
        elif what == "lies":
            code, said = run("refresh")
            if code: return f"{at}: expected no stop, got: {said[-900:]}"
        elif what == "silent":
            if any(w in said for w in args): return f"{at}: it said {said[-900:]}"
        elif what == "differs":
            code, said = run("audit")
            if not code or args[0] not in said: return f"{at}: expected {args[0]}, got: {said[-600:]}"
        elif what == "says":
            command, *flags = args[0].split()
            both = [str(work / f"{now}.each"), "to", str(work / f"{now + 1}.each")] if command in TWO else None
            _, said = run(command, *flags, files=both)
            for words in args[1:]:
                if words not in said: return f"{at}: expected {words}, got: {said[-1500:]}"
        elif what == "see":
            got = sql(db, args[0] + ";")
            if not alike(got, args[1]): return f"{at}: expected {args[1]}, got {got}"
        elif what == "alike":
            got, other = sql(db, args[0] + ";"), sql(db, args[1] + ";")
            if not got or not alike(got, other): return f"{at}: {got[:8]}\n   but {other[:8]}"
        else: raise SystemExit(f"no step is called {what}")
    shutil.rmtree(work, ignore_errors=True)
    return "ok"


def main():
    WORK.mkdir(parents=True, exist_ok=True)
    t = time.time()
    names = [n for n in STORIES if not want or any(w in n for w in want)]
    if part := os.environ.get("PART"): i, n = map(int, part.split("/")); names = names[i - 1::n]        # PART=1/3: one third of the stories
    with ThreadPoolExecutor(int(os.environ.get("CASES", "4"))) as pool: results = list(zip(names, pool.map(play, names)))
    for n, r in results: print(f"  {'ok  ' if r == 'ok' else 'FAIL'} {n}" + ("" if r == "ok" else "\n       " + r.replace("\n", "\n       ")))
    good = sum(r == "ok" for _, r in results)
    print(f"{engine}: {good} of {len(results)} stories as told, {time.time() - t:.0f} s"); sys.exit(good != len(results))
