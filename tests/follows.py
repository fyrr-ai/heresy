"""`follows`: a text of SQL that is asked only about what has changed must give the same as when it is asked about everything.

follows.py <duck|click> [seeds] [steps]
Random events that come late, come again, move to another person and another day. After every load the tables must equal a build from nothing.
With PLANT=follows (the refresh forgets what the text follows) this test must fail, or it proves nothing.
"""
import os, pathlib, random, re, shutil, subprocess, sys, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent.parent
LANG = os.environ.get("HERESY", str(HERE / "target/release/sin"))
DUCK, CLICK = os.environ["DUCKDB"], os.environ["CLICKHOUSE"]
engine = sys.argv[1]; seeds = int(sys.argv[2]) if len(sys.argv) > 2 else 3; steps = int(sys.argv[3]) if len(sys.argv) > 3 else 6
WORK = pathlib.Path(os.environ.get("WORK", HERE / "target/follows")) / engine
SOURCE = """days in 'UTC'
source raw.events { id int  person int or null means none  seen time  size int  stamp time  key id  arrives by stamp }
each event is one id in raw.events latest by stamp { time seen  measure events = count() }
"""
VISITS = """
    select person, no, min(seen) as first, count(*) as n, sum(size) as size from (
      select person, seen, size, id, sum(fresh) over (partition by person order by seen, id rows between unbounded preceding and current row) as no from (
        select person, seen, size, id, case when before is null or seen > before + interval 30 minute then 1 else 0 end as fresh from (
          select coalesce(e.person, -1) as person, e.seen as seen, e.size as size, e.id as id,
                 max(e.seen) over (partition by e.person order by e.seen, e.id rows between unbounded preceding and 1 preceding) as before
          from {event} as e) as a) as b) as c
    group by person, no"""
LATEST = "(select id, argMax(person, stamp) as person, argMax(seen, stamp) as seen, argMax(size, stamp) as size from raw.events group by id)" if engine == "click" else "(select id, (arg_max(struct_pack(p := person), stamp)).p as person, arg_max(seen, stamp) as seen, arg_max(size, stamp) as size from raw.events group by id)"
if engine == "click": LATEST = LATEST.replace("argMax(person, stamp) as person", "argMax(tuple(person), stamp).1 as person").replace("argMax(seen, stamp) as seen", "argMax(events.seen, stamp) as seen")
PROGRAMS = {
    # visits of one person: only the visits of persons with a new event are computed
    "a thing": SOURCE + 'each visit is one person, no from sql """' + VISITS + '\n""" { person int  no int  first time  n int  size int  follows event by person else -1 as person } { time first  measure visits = count()  measure longest = max(n) }\n'
               "table mart.visits = person, no, first, n, size of each visit\ntable mart.daily = visits, longest by day\n",
    # the days of a source that sends a row again: the day that it had, and the day that it has
    "a source": SOURCE + f'each total is one day, person from sql """\n    select cast(seen as date) as day, coalesce(person, -1) as person, count(*) as n, sum(size) as size from {LATEST} as l group by 1, 2\n"""'
                " { day date  person int  n int  size int  follows raw.events by day(seen) as day } { time day  measure total = sum(size) }\ntable mart.totals = day, person, n, size of each total\ntable mart.daily = total by day\n",
    # two things by two names: whoever has changed in one of them
    "two things": SOURCE + "source raw.people { person int  town text  stamp time  key person  arrives by stamp }\neach someone is one person in raw.people latest by stamp\n"
                  'each stay is one person, day from sql """\n    select e.person as person, cast(e.seen as date) as day, max(p.town) as town, count(*) as n, max(t.n) as together\n'
                  "    from {event} as e left join {someone} as p on p.person = e.person join (select cast(seen as date) as day, count(*) as n from {event} as x group by 1) as t on t.day = cast(e.seen as date)\n    where e.person is not null group by 1, 2\n"
                  '""" { person int  day date  town text or null means none  n int  together int  follows someone by person  follows event by day(seen) as day } { time day  measure stays = count() }\ntable mart.stays = person, day, town, n, together of each stay\ntable mart.daily = stays by day\n',
}


def sql(db, text):
    cmd = [DUCK, "-no-agent", "-bail", db] if engine == "duck" else [CLICK, "local", "--multiquery", "--path", db]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True)
    if r.returncode or "Error" in r.stderr: raise SystemExit("load failed: " + r.stderr[:800])


def play(job):
    name, merging, seed = job
    r = random.Random(seed * 100 + merging)
    work = WORK / f"{name.replace(' ', '_')}_{merging}_{seed}"; shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    db, program = str(work / "db"), work / "p.each"; program.write_text(PROGRAMS[name])
    i = engine == "click"
    kind = " engine = " + ("ReplacingMergeTree(stamp) order by " if merging else "MergeTree order by ") if i else ""
    N, I, T, X = ("Nullable(Int64)", "Int64", "DateTime64(3, 'UTC')", "String") if i else ("BIGINT", "BIGINT", "TIMESTAMP", "VARCHAR")
    sql(db, ("create database if not exists raw;" if i else "create schema raw;") + f"create table raw.events(id {I}, person {N}, seen {T}, size {I}, stamp {T}){kind}{'id' if i else ''}; create table raw.people(person {I}, town {X}, stamp {T}){kind}{'person' if i else ''};")
    n, computed, said = 0, [], ""
    for step in range(steps):
        now = f"2026-03-{step + 2:02} 0{step % 10}:00:00"
        moment = lambda: f"2026-0{r.choice([2, 2, 3])}-{r.randrange(1, 20):02} {r.randrange(9, 12):02}:{r.randrange(60):02}:00"
        who = lambda: None if r.random() < .05 else r.randrange(30)
        ids = [n + k for k in range(r.choice([1, 2, 5]) if step else 120)]; n += len(ids)
        again = r.sample(range(n - len(ids)), min(r.choice([0, 1, 3]), n - len(ids))) if step else []
        rows = [(k, who(), moment(), r.randrange(100), now) for k in ids + again]
        text = "insert into raw.events values " + ", ".join("(" + ", ".join("NULL" if v is None else repr(v) for v in row) + ")" for row in rows) + ";"
        if step == 0 or r.random() < .4: text += "insert into raw.people values " + ", ".join(f"({p}, '{r.choice('xyz')}', '{now}')" for p in (range(25) if step == 0 else [r.randrange(30)])) + ";"
        if merging and r.random() < .5: text += "optimize table raw.events final;"
        sql(db, text)
        run = lambda c: subprocess.run([LANG, c, "--unsaid", "--db=" + db, *(["--click"] if i else []), str(program)], capture_output=True, text=True)
        x = run("refresh"); said = x.stdout + x.stderr
        if x.returncode: return f"step {step}: {said[-900:]}"
        computed += [int(m[1]) for m in re.finditer(r"_kept\.(?:visit|total|stay)_0\s+computed\s+(\d+)", said)]
        a = run("audit")
        if a.returncode: return f"step {step}: not equal to a full build\n{a.stdout[:600]}{a.stderr[:300]}"
    shutil.rmtree(work, ignore_errors=True)
    # it must have been asked for less than everything, or nothing was tested
    whole = merging and name == "a source"
    if whole != ("cannot follow" in said): return "said nothing about a table that throws versions away" if whole else f"does not follow: {said}"
    if not whole and not any(c < computed[0] / 2 for c in computed[1:]): return f"always computed everything: {computed}"
    return "ok"


t = time.time()
jobs = [(name, m, s) for name in PROGRAMS for m in ([0, 1] if engine == "click" else [0]) for s in range(1, seeds + 1)]
with ThreadPoolExecutor(int(os.environ.get("CASES", "4"))) as pool: results = list(zip(jobs, pool.map(play, jobs)))
bad = [(j, x) for j, x in results if x != "ok"]
for (name, m, s), x in bad[:6]: print(f"  FAIL {name}{' that merges' if m else ''}, seed {s}: {x}")
print(f"{engine}: {len(results) - len(bad)} of {len(results)} histories equal a full build after each of {steps} loads, {time.time() - t:.0f} s"); sys.exit(bool(bad))
