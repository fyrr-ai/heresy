#!/usr/bin/env python3
"""The README of a language that hates lies must not lie: everything it shows is run again and compared.

    python3 tests/readme.py            checks README.md
    python3 tests/readme.py --write    writes the shown files and outputs into it

Needs `sin`, `duckdb` and `z3` on the path.
"""
import csv, datetime, os, pathlib, re, shutil, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
README = ROOT / "README.md"
ENV = {k: os.environ[k] for k in ("PATH", "HOME", "TMPDIR", "LANG", "DUCKDB", "CLICKHOUSE", "Z3") if k in os.environ}      # nothing else: duckdb prints other tables for an agent
wrong = []


def run(command, room, code=0):
    r = subprocess.run(["bash", "-c", command], cwd=room, env=ENV, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    if r.returncode != code: wrong.append(f"`{command}` ended with {r.returncode}\n{r.stdout}{r.stderr}")
    return (r.stdout + r.stderr).rstrip("\n")


def expect(what, shown, real):
    if shown != real: wrong.append(f"{what}\n--- shown\n{shown}\n--- real\n{real}")


def cells(line): return [c.strip() for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def rows(text, mark):
    """The body of the table under a mark."""
    return [cells(l) for l in text.split(mark)[1].split("\n\n")[0].strip().split("\n")[2:]]


def main():
    room = pathlib.Path(tempfile.mkdtemp()); shutil.copytree(ROOT / "examples", room / "examples")
    text = README.read_text()

    def block(m):
        kind, what, fence, shown = m.groups()
        real = (ROOT / what).read_text().rstrip("\n") if kind == "file" else run(what, room, 1 if "sin check" in what else 0)
        if "--write" not in sys.argv: expect(what, shown, real)
        return f"<!-- {kind}: {what} -->\n```{fence}\n{real}\n```"
    text = re.sub(r"<!-- (file|run): (.*?) -->\n```(\w+)\n(.*?)\n```", block, text, flags=re.S)
    if "--write" in sys.argv: README.write_text(text)

    # the result of the quick start
    slime = room / "examples/slime"
    expect("sin check *.each", "fine: 5 kinds of rows, 4 numbers, 2 outputs", run("sin check *.each", slime))
    real = list(csv.reader(run("sin sql *.each | duckdb -csv slime.duckdb", slime).split("\n")[1:5]))
    day = lambda d: str(datetime.datetime.strptime(f"2026 {d}", "%Y %b&nbsp;%d").date())
    expect("mart.daily", sorted([day(r[0]), r[1]] + [float(x) for x in r[2:6]] for r in rows(text, "<!-- mart.daily -->")), sorted(r[:2] + [float(x) for x in r[2:]] for r in real))
    lines = run("cat *.each | wc -l", slime).strip(), run("sin sql *.each | wc -l", slime).strip()
    if "Both files have {} lines, and {} lines of SQL come out".format(*lines) not in text: wrong.append("{} lines go in and {} come out".format(*lines))

    run("sin check tour/tour.each", room / "examples"); expect("sin test tour.each", "1 examples hold", run("sin test tour/tour.each", room / "examples"))

    # the sins
    sins = rows(text, "<!-- sins -->"); expect("sins", 7, len(sins))
    for name, _, says, _, why in sins:
        program, (number, query) = re.search(r"\((.*?)\)", name)[1], re.search(r"\[([\d.]+).*?\]\((.*?)\)", says).groups()
        real = run(f"sin check {program}", room, 1)
        if why not in " ".join(real.split()): wrong.append(f"{program} does not say: {why}\n{real}")
        expect(query, float(number), float(run(f"duckdb -csv < {query}", room).split("\n")[1]))

    # the changes
    old = (slime / "slime.each").read_text(); shutil.copytree(slime, room / "before")
    def same(*changes):
        new = old
        for a, b in changes: assert new.count(a) == 1, a; new = new.replace(a, b)
        (slime / "slime.each").write_text(new); return run("sin same ../../before/*.each to *.each", slime)
    answers = [same(("measure revenue = sum(eur)", "measure revenue = sum(eur) where not (status = 'cancelled')")),
               same(("('paid', 'shipped')", "('shipped', 'paid')"), ("  eur     = amount * rate.eur_per_unit", "  _rate   = rate.eur_per_unit\n  eur     = amount * _rate")),
               same(("customer or missing", "customer or skip"))]
    for (change, says), real in zip(rows(text, "<!-- same -->"), answers):
        if says.split(",")[0] not in real or ("proven" in says) != ("proven" in real): wrong.append(f"{change}: {says}\n--- real\n{real}")
    if f"```text\n{answers[2]}\n```" not in text: wrong.append(f"`sin same` says\n{answers[2]}")

    # no link goes nowhere
    heads = {re.sub(r"[^\w\- ]", "", h.lower()).replace(" ", "-") for h in re.findall(r"^#+ (.*)$", re.sub(r"```.*?```", "", text, flags=re.S), re.M)}
    for link in re.findall(r"\]\(([^)\s]+)\)|(?:href|src)=\"([^\"]+)\"", text):
        link = link[0] or link[1]
        if not (link.startswith("http") or link[1:] in heads if link[0] in "#h" else (ROOT / link).exists()): wrong.append(f"{link} leads nowhere")

    shutil.rmtree(room)
    print("\n\n".join(wrong) or "the README tells the truth"); sys.exit(bool(wrong))


main()
