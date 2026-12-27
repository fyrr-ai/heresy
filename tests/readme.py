#!/usr/bin/env python3
"""The README of a language that hates lies must not lie: everything it shows is run again and compared.

    python3 tests/readme.py            checks README.md
    python3 tests/readme.py --write    writes the shown files and outputs into it

Needs `sin`, `duckdb` and `z3` on the path.
"""
import csv, datetime, json, math, os, pathlib, re, shutil, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
README = ROOT / "README.md"
ENV = {k: os.environ[k] for k in ("PATH", "HOME", "TMPDIR", "LANG", "DUCKDB", "CLICKHOUSE", "Z3") if k in os.environ}      # nothing else: duckdb prints other tables for an agent
wrong = []


def run(command, room, code=0):
    r = subprocess.run(["bash", "-c", command], cwd=room, env=ENV, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    if r.returncode != code: wrong.append(f"`{command}` ended with {r.returncode}\n{r.stdout}{r.stderr}")
    return "\n".join(l for l in (r.stdout + r.stderr).rstrip("\n").split("\n") if not l.startswith("hint: -agent"))      # duckdb talks to agents


def expect(what, shown, real):
    if shown != real: wrong.append(f"{what}\n--- shown\n{shown}\n--- real\n{real}")


def cells(line): return [c.strip() for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def rows(text, mark):
    """The body of the table under a mark."""
    return [cells(l) for l in text.split(mark)[1].split("\n\n")[0].strip().split("\n")[2:]]


def main():
    text, rooms = README.read_text(), []

    def fresh():
        rooms.append(pathlib.Path(tempfile.mkdtemp())); shutil.copytree(ROOT / "examples", rooms[-1] / "examples"); return rooms[-1]

    def block(m):
        kind, what, fence, shown = m.groups()
        real = (ROOT / what).read_text().rstrip("\n") if kind == "file" else run(what, fresh(), int(kind[3:] or 0))
        if "--write" not in sys.argv: expect(what, shown, real)
        return f"<!-- {kind}: {what} -->\n```{fence}\n{real}\n```"
    text = re.sub(r"<!-- (file|run(?: \d)?): (.*?) -->\n```(\w+)\n(.*?)\n```", block, text, flags=re.S)
    if "--write" in sys.argv: README.write_text(text)

    # the result of the quick start
    room = fresh(); slime = room / "examples/slime"; run("duckdb slime.duckdb < data.sql", slime)
    expect("sin check *.each", "fine: 5 kinds of rows, 4 numbers, 2 outputs", run("sin check *.each", slime).split("\n")[0])
    real = list(csv.reader(run("sin sql *.each | duckdb -csv slime.duckdb", slime).split("\n")[1:5]))
    day = lambda d: str(datetime.datetime.strptime(f"2026 {d}", "%Y %b&nbsp;%d").date())
    expect("mart.daily", sorted([day(r[0]), r[1]] + [float(x) for x in r[2:6]] for r in rows(text, "<!-- mart.daily -->")), sorted(r[:2] + [float(x) for x in r[2:]] for r in real))
    lines = run("cat *.each | wc -l", slime).strip(), run("sin sql *.each | wc -l", slime).strip()
    if "Both files have {} lines, and {} lines of SQL come out".format(*lines) not in text: wrong.append("{} lines go in and {} come out".format(*lines))

    run("sin check tour/tour.each", room / "examples"); expect("sin test tour.each", "1 examples hold", run("sin test tour/tour.each", room / "examples"))

    # a source that lies
    deploy, daily = "sin deploy *.each | duckdb -bail slime.duckdb > /dev/null", "duckdb -csv slime.duckdb 'from mart.daily order by all'"
    run(deploy, slime); before = run(daily, slime); run("duckdb slime.duckdb \"insert into raw.customers values (1, 'DE')\"", slime); run(deploy, slime, 1)
    expect("mart.daily after a source has lied", before, run(daily, slime))
    expect("without the question", True, "2026-10-30,DE,2,190.000000,0,450" in run("sin sql *.each | duckdb -csv slime.duckdb", slime))

    # the sins
    sins = rows(text, "<!-- sins -->"); expect("sins", 7, len(sins))
    for name, _, says, _, why in sins:
        program, (number, query) = re.search(r"\((.*?)\)", name)[1], re.search(r"\[([\d.]+).*?\]\((.*?)\)", says).groups()
        real = run(f"sin check {program}", room, 1)
        if why not in " ".join(real.split()): wrong.append(f"{program} does not say: {why}\n{real}")
        expect(query, float(number), float(run(f"duckdb -csv < {query}", room).split("\n")[1]))

    # the changes
    old = (slime / "slime.each").read_text(); shutil.copytree(slime, room / "before")
    def same(code, *changes):
        new = old
        for a, b in changes: assert new.count(a) == 1, a; new = new.replace(a, b)
        (slime / "slime.each").write_text(new); return run("sin same ../../before/*.each to *.each", slime, code)
    answers = [same(0, ("measure revenue = sum(eur)", "measure revenue = sum(eur) where not (status = 'cancelled')")),
               same(0, ("('paid', 'shipped')", "('shipped', 'paid')"), ("  eur     = amount * rate.eur_per_unit", "  _rate   = rate.eur_per_unit\n  eur     = amount * _rate")),
               same(2, ("in ('paid', 'shipped') not ('cancelled')", "in ('shipped') not ('paid', 'cancelled')"))]
    for (change, says), real in zip(rows(text, "<!-- same -->"), answers):
        if says.split(",")[0] not in real or ("proven" in says) != ("proven" in real): wrong.append(f"{change}: {says}\n--- real\n{real}")
    if f"```text\n{answers[2]}\n```" not in text: wrong.append(f"`sin same` says\n{answers[2]}")
    guess = same(1, ("day     = day(ordered_at)", 'day date = duck"""cast({ordered_at} as date)"""'))
    if "tried and not proven" not in guess: wrong.append(f"a change that nobody can prove\n{guess}")

    # who notices: the claims are what bench/ says, and SQL and Heresy are asked again
    bench = ROOT / "bench"; page = (bench / "README.md").read_text(); marks = json.loads((bench / "results.json").read_text())["mistakes"]
    caught = {t: sum(bool(m[t]) for m in marks) for t in ("SQL", "dbt", "Heresy")}; early = sum((m["Heresy"] or "").startswith("compiler") for m in marks)
    tests = [t for f in (bench / "shop/dbt/models").rglob("*.yml") for t in re.findall(r"\b(?:unique|not_null|accepted_values|relationships)\b", re.sub(r"#.*", "", f.read_text()))]
    for says in (f"We put {len(marks)} mistakes into the same small project. SQL caught none of them, dbt caught {caught['dbt']} with {len(tests)} tests, and Heresy caught [{caught['Heresy']}](#who-notices) without a test", f"Of the {caught['Heresy']} that Heresy caught, {early} did not compile and {caught['Heresy'] - early} stopped"):
        if caught["SQL"] or says not in " ".join(text.split()): wrong.append(f"bench/results.json does not say: {says}")
    expect("bench/README.md", [[r[0]] + ["got away" not in c for c in r[1:]] for r in rows(page, "<!-- mistakes -->")], [[m["what"]] + [bool(m[t]) for t in caught] for m in marks])
    run("python3 bench/run.py --check SQL Heresy > /dev/null", ROOT)
    speed = json.loads((bench / "results.json").read_text())["speed"]; short = lambda s: f"{s:.2g}"
    expect("the speed in bench/README.md", rows(page, "<!-- speed -->"), [[t, short(s["one line"]), short(s["all"])] for t, s in speed.items()])
    says = "takes {} s with Heresy, {} s with dbt 2.0 and {} s with dbt 1.12".format(*(short(s["all"]) for s in speed.values()))
    if says not in " ".join(text.split()): wrong.append(f"bench/results.json says: {says}")
    takes = [f"{short(s['one line'])} seconds" for s in speed.values()]
    if re.findall(r"takes ([\d.]+ seconds)", text) != takes: wrong.append(f"the picture of the speed says other numbers than {takes}")

    # the real bug fixes: the second hundred counts, the first one helped to improve the compiler
    judges = lambda r, tool: (r[f"{tool} 1"], r[f"{tool} 2"])
    def count(real, tool, v): return [sum(judges(r, tool).count(v) >= n for r in real) for n in (2, 1)]
    old, real = ([r for r in csv.DictReader(open(bench / "real.csv")) if r["hundred"] == h] for h in ("first", "second")); expect("the fixes", (100, 100), (len(old), len(real)))
    ours, dbt, usual = count(real, "heresy", "A"), count(real, "dbt", "yes"), [r for r in real if "yes" in judges(r, "dbt")]; there = {v: sum(r["tests there"] == v for r in usual) for v in ("yes", "no", "unknown")}
    def place(r): h, d = judges(r, "heresy"), r in usual; return [("A" in h and d), "A" in h, d, "S" in h, "D" in h, "N" in h, True].index(True)
    expect("the judges in bench/README.md", [r[1:] for r in rows(page, "<!-- judges -->")], [[str(n) for n in pair] for pair in (ours, dbt)])
    expect("the reasons in bench/README.md", [r[1] for r in rows(page, "<!-- why -->")], [str(sum(place(r) == k for r in real)) for k in range(7)])

    # the new reports: what two models wrote in dbt, in dbt with a page of questions, and in Heresy
    trial, tools = list(csv.DictReader(open(bench / "reports.csv"))), ("dbt", "questions", "heresy"); bad = lambda r, tool, k: "mistake" in r[f"{tool} {k}"]
    each = {t: [sum(bad(r, t, k) for r in trial) for k in "12"] for t in tools}; all_ = {t: sum(each[t]) for t in tools}; n = 2 * len(trial); ask = len(re.findall(r"^\d+\. ", (bench / "questions.md").read_text(), re.M))
    through = {t: sum(r[f"{t} compared"] == "equal" and (bad(r, t, 1) or bad(r, t, 2)) for r in trial) for t in tools}
    expect("the reports in bench/README.md", [r[1:] for r in rows(page, "<!-- reports -->")], [[str(x[t]) for t in tools] for x in ({t: each[t][0] for t in tools}, {t: each[t][1] for t in tools}, all_, through)])
    better, worse = (sum(bad(r, a, k) > bad(r, b, k) for r in trial for k in "12") for a, b in (("dbt", "heresy"), ("heresy", "dbt"))); luck = 2 * sum(math.comb(better + worse, i) for i in range(worse + 1)) / 2 ** (better + worse)
    sql = sum(r[f"plain SQL {k}"] == "yes" for r in trial for k in "12")

    # two authors who do not know of each other: every pair, once from either side
    pairs = list(csv.DictReader(open(bench / "authors.csv"))); sides = [(r, r[a], r[f"{a} author"]) for r in pairs for a in ("one", "other")]; wrote = {(r["request"], who): how for r, how, who in sides}
    noticed = lambda how, *say: [sum(h == how and (not say or r["sin same"] in say) for r, h, _ in sides), len({k for k, h in wrote.items() if h == how})]
    bad_, seen, good, vain, open_ = noticed("wrong"), noticed("wrong", "other", "refused")[0], noticed("right"), noticed("right", "other", "refused")[0], noticed("right", "tried")[0]
    expect("the authors in bench/README.md", [r[1:] for r in rows(page, "<!-- authors -->")], [[str(bad_[0]), str(seen)], [str(good[0]), str(vain)]])

    for what, says in ((text, f"wrote the same {len({r['request'] for r in pairs})} changes, and {bad_[1]} of the {len(wrote)} programs were wrong. We compared each of these with the programs of the other four models, and {seen} of the {bad_[0]} comparisons noticed it."),
                       (text, f"Right programs were questioned in vain in {vain} of {good[0]} comparisons."), (text, f"of the {len(trial)} reports above, only {through['dbt']} were wrong in the same way from both models"),
                       (page, f"One of the {bad_[1]} wrong programs with"), (page, f"One of the {good[1]} right programs with"), (page, f"The {bad_[0] - seen} that got through belong to one request"),
                       (page, f"In {open_} more of the {good[0]} `sin same` found no difference"), (page, f"it is {vain + open_} of {good[0]}"),
                       (text, f"Of 100 real mistakes from public projects, Heresy would have caught {ours[0]} to {ours[1]} and the usual dbt tests {dbt[0]} to {dbt[1]}."),
                       (text, f"dbt tests would have caught {dbt[0]} to {dbt[1]} of the mistakes, but the right test was there only {there['yes']} times. Heresy would have caught {ours[0]} to {ours[1]} without a test"),
                       (page, f"Of these {dbt[1]} mistakes, the tests in the project would have caught {there['yes']}. For {there['no']} nobody had written the test. For {there['unknown']} we cannot tell"),
                       (page, "The first hundred gave {} to {}".format(*count(old, "heresy", "A"))),
                       (text, f"In dbt {all_['dbt']} of the {n} were wrong and nothing complained, in Heresy {all_['heresy']}. In dbt with [a page of {ask} questions](bench/questions.md) it was {all_['questions']}."),
                       (page, f"From dbt to Heresy {better} reports got better and {worse} got worse. If both were equally good, a difference this large would still come up in {luck:.0%} of".replace("%", "")),
                       (page, f"It was {(all_['dbt'] - all_['heresy']) / n:.0%} of 100".replace("%", "")),
                       (text, f"{sql} of the {n} programs in our test"), (page, f"{sql} of the {n} programs in Heresy contain")):
        if says not in " ".join(what.split()): wrong.append(f"the data in bench/ say: {says}")

    # no link goes nowhere
    def heads(words): return {re.sub(r"[^\w\- ]", "", h.lower()).replace(" ", "-") for h in re.findall(r"^#+ (.*)$", re.sub(r"```.*?```", "", words, flags=re.S), re.M)}
    for here, words in [(README, text), (bench / "README.md", page)] + [(f, f.read_text()) for f in (ROOT / "CONTRIBUTING.md", *(ROOT / "docs").glob("*.md"))]:
        for link in (a or b for a, b in re.findall(r"\]\(([^)\s]+)\)|(?:href|src)=\"([^\"]+)\"", words)):
            file, _, head = link.partition("#"); goal = here.parent / file if file else here
            if not (link.startswith("http") or goal.exists() and (not head or head in heads(goal.read_text()))): wrong.append(f"{link} in {here.name} leads nowhere")
    for picture in (ROOT / "docs/assets").rglob("*.*"):
        if str(picture.relative_to(ROOT)) not in text: wrong.append(f"nobody sees {picture.name}")

    for r in rooms: shutil.rmtree(r)
    print("\n\n".join(wrong) or "the README tells the truth"); sys.exit(bool(wrong))


main()
