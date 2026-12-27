"""names.py <duck|click>: a program full of names that the compiler, SQL or an engine use themselves says the same as its twin with harmless names."""
import json, os, pathlib, random, re, shutil, subprocess, sys
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
HERE = pathlib.Path(__file__).resolve().parent.parent; LANG = os.environ.get("HERESY", str(HERE / "target/release/sin")); engine = sys.argv[1]; WORK = pathlib.Path(os.environ.get("WORK", "/tmp/names")) / engine
shutil.rmtree(WORK, ignore_errors=True); WORK.mkdir(parents=True)
NASTY = ["k_id", "key", "value", "w", "d0", "m0", "n0", "h", "one", "l_g", "here", "group", "order", "select", "from", "count", "sum", "u", "picked", "total", "cost", "weight", "made", "newest", "seen", "keys", "t", "g", "r", "p"]
FUNCTIONS = {"count", "sum"}; WORDS = {"key", "from", "at"}
def twin(text):
    out = []
    for line in text.split("\n"):
        code, dash, note = line.partition("--")
        def new(m):
            w, after = m[0], code[m.end():]
            if w not in NASTY or (w in FUNCTIONS and after.startswith("(")) or (w == "key" and not re.match(r"\s+int", after)) or (w == "from" and re.match(r"\s+sql", after)) or (w == "one" and code[:m.start()].endswith(" is ")): return w
            return "plain_" + w
        out.append(re.sub(r"[A-Za-z_][A-Za-z_0-9]*", new, code) + dash + note)
    return "\n".join(out)
raw, names = ((HERE / "tests/names" / f).read_text() for f in ("raw.each", "names.each"))
(WORK / "raw.each").write_text(raw); (WORK / "names.each").write_text(names); (WORK / "raw2.each").write_text(twin(raw)); (WORK / "names2.each").write_text(twin(names))
r = random.Random(7); lit = lambda v: "NULL" if v is None else "'" + v + "'" if isinstance(v, str) else str(v)
T = {"int": ("INT", "Int32"), "decimal": ("DECIMAL(18,4)", "Decimal(18,4)"), "text": ("VARCHAR", "String"), "date": ("DATE", "Date"), "time": ("TIMESTAMP", "DateTime64(3, 'UTC')")}
def tables(text): return {m[1]: re.findall(r"(\w+)\s+(int|decimal|text|date|time)\b( \[[^\]]*\])?( or null)?", m[2]) for m in re.finditer(r"source (\S+) \{(.*?)\n?\}", text, re.S)}
A, B = tables(raw), tables(twin(raw))
def q(n): return f'"{n}"' if engine == "duck" else f"`{n}`"
def ddl(ts):
    out = "CREATE SCHEMA raw;\n" if engine == "duck" else "CREATE DATABASE raw;\n"
    for t, cols in ts.items():
        s, n = t.split("."); body = ", ".join(f"{q(c)} " + (T[ty][0] if engine == "duck" else f"Nullable({T[ty][1]})" if null else T[ty][1]) for c, ty, _, null in cols)
        out += f"CREATE TABLE {s}.{q(n)} ({body})" + (";\n" if engine == "duck" else " ENGINE = MergeTree ORDER BY tuple();\n")
    return out
def step(n):
    at = f"2026-11-{n:02} 0{n % 9}:00:00"; day = lambda: f"2026-{r.choice(['10', '11'])}-{r.randrange(1, 29):02}"; rows = {t: [] for t in A}
    for t, cols in A.items():
        for i in range(r.randrange(2, 9)):
            row = [r.randrange(1, 9) if c in ("id", "one") else f"{at[:17]}{i:02}" if c == "v" else r.choice(["USD", "CZK"]) if c in ("currency", "group") else 1 if c == "order" else r.choice([1, 2, 5, 0.5]) if ty == "decimal" else r.randrange(0, 5) if ty == "int" else day() if ty == "date" else f"{day()} {r.choice(['12', '23'])}:30:00" if ty == "time" else r.choice(["x", "y"] + ([None] if null else [])) for c, ty, _, null in cols]
            rows[t].append(row)
    seen = set(); rows["raw.t"] = [x for x in rows["raw.t"] if not ((x[0], x[10]) in seen or seen.add((x[0], x[10])))]
    return "".join(f"INSERT INTO {{{t}}} VALUES " + ", ".join("(" + ", ".join(lit(v) for v in x) + ")" for x in v) + ";\n" for t, v in rows.items() if v)
def sql(db, text, out=False):
    cmd = [os.environ["DUCKDB"], "-no-agent", "-csv", "-noheader", str(db)] if engine == "duck" else [os.environ["CLICKHOUSE"], "local", "--multiquery", "--path", str(db), "--output-format", "CSV"]
    p = subprocess.run(cmd, input=text, capture_output=True, text=True, env=os.environ | {"TZ": "UTC"}); assert p.returncode == 0, p.stderr[-600:]; return p.stdout
flag = ["--click"] if engine == "click" else []; one, two = WORK / "one", WORK / "two"
sql(one, ddl(A)); sql(two, ddl(B)); bad = 0
pairs = list(zip(re.findall(r"^table (\S+)", names, re.M), re.findall(r"^table (\S+)", twin(names), re.M)))
name = lambda t: ".".join(q(p) for p in t.split("."))
for n in range(1, 9):
    text = step(n)
    for db, ts, files in ((one, A, ("raw.each", "names.each")), (two, B, ("raw2.each", "names2.each"))):
        s = text
        for t, t2 in zip(A, ts): s = s.replace("{" + t + "}", name(t2))
        sql(db, s)
        for cmd in ("refresh", "audit"):
            p = subprocess.run([LANG, cmd, "--accept", "--lenient", f"--db={db}", *flag, *[str(WORK / f) for f in files]], capture_output=True, text=True)
            if p.returncode: print(f"step {n}: {cmd} of {files[1]} failed\n{p.stdout[-900:]}{p.stderr[-900:]}"); sys.exit(1)
    for a, b in pairs:
        x, y = (sorted(sql(d, f"SELECT * FROM {name(t)};").splitlines()) for d, t in ((one, a), (two, b)))
        if x != y: bad += 1; print(f"step {n}: {a} differs: {[l for l in x if l not in y][:2]} / {[l for l in y if l not in x][:2]}")
print(f"{engine}: 8 refreshes, {len(pairs)} tables, {len(NASTY)} names that belong to somebody else: {'the same as with harmless names' if not bad else str(bad) + ' differences'}")
sys.exit(bad > 0)
