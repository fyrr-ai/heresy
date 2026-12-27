"""A column under another name is the same column. Every story once more with other names for the columns of its sources: words that the compiler itself
writes into SQL. ClickHouse takes `stamp AS version` for the column `version`, and a check that reads the wrong one finds nothing; where two values have one
name, one of them is read twice. Where something is told, these are words of the checks. Everywhere else they are taken out of the SQL of the program, so
that a new word is tried as soon as somebody writes it.

renamed.py <duck|click> [seed] [word in the story]      ROUNDS=all: every column gets every word
"""
import importlib, os, random, re, subprocess, sys

engine, seed, want = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "1", sys.argv[3:]
sys.argv = [sys.argv[0], engine]
import stories

WORDS = """version row_count value one another lo hi mid alike of_all for_example key_count expected new_rows median_so_far median_now partner written spelled there_is fine whole parts in_it
later was on_ e_0 lo_0 hi_0 u_0 e_1 lo_1 hi_1 u_1 check_no weak first last newest a b c d e f g h i k l m n o p r s t u v w x z a0 a1 b0
c0 d0 e0 f0 fk0 g0 h0 k0 l0 m0 n0 p1 t0 u0 v0 added after all_are amount before bit changed col cols computed cost found holds hours how_many kv like_others longest_so_far lost made
most_so_far name none note now_x of_rows old_rows old_twins others_look_like pairs percent_at_most_so_far price says score seen sig so_many so_many_so_far some_x source stop total ty usual
what without_a_value""".split()
# the calendar and the functions, and what a name says: `user_id` is read as the number of something, `is_now` and `type` as something that somebody has to ask for
STAY = re.compile(r"(day|week|month|quarter|year|hour|now|count|sum|min|max|avg|kind|state|time|text|key|.*_(id|key|ref|no|number|uuid)|.*reference)$")


def columns(programs):
    bodies = [b for p in programs for b in re.findall(r"source \S+ \{(.*?)\}", re.sub(r"--[^\n]*", "", p), re.S)]
    return [c for c in dict.fromkeys(c for b in bodies for c in re.findall(r"(\w+)\s+(?:int|text|state|kind|decimal|date|time|bool|float)\b", b)) if not STAY.match(c)]


def written(programs, flags):
    """The names that the compiler gives in the SQL of these programs."""
    out, f = [], stories.WORK / "written.each"
    for p in programs:
        f.write_text(p)
        said = subprocess.run([stories.LANG, "sql", *flags, *(["--click"] if engine == "click" else []), f], capture_output=True, text=True).stdout
        out += re.findall(r"\bAS ([a-z]\w*)", said)
    return [w for w in dict.fromkeys(out) if not w.endswith("__") and not re.fullmatch(r"x_[0-9a-f]{8}", w)]


def renamed(told, names):
    """A program, the steps, the words that are expected: the same with other names."""
    word = re.compile(r"(?<![\w$])(" + "|".join(map(re.escape, names)) + r")(?!\w)")
    new = lambda x: word.sub(lambda m: names[m[0]], x) if isinstance(x, str) else type(x)(map(new, x)) if isinstance(x, (list, tuple)) else x
    programs, steps, flags = told
    return new(programs), tuple(s if s[0] == "refused" else (s[0], *map(new, s[1:])) for s in steps), flags


def says(steps): return any(s[0] in ("stops", "says", "differs") or s[0] in ("refresh", "accept") and len(s) > 1 and s[1] for s in steps)


main, stories.main = stories.main, lambda: None
for f in ("cases", "found", "native", "look"): importlib.import_module(f)
stories.WORK.mkdir(parents=True, exist_ok=True)
r, new = random.Random(seed), {}
for name, told in stories.STORIES.items():
    have, taken = columns(told[0]), set(re.findall(r"\w+", str(told)))
    if not have or want and not any(w in name for w in want) or "names that" in name or any(w.endswith("__") for w in taken): continue     # those are about names
    free = [w for w in (WORDS if says(told[1]) else written(told[0], told[2])) if w not in taken]
    if not free: continue
    r.shuffle(free)
    free += [f"plain_{i}" for i in range(len(have) - len(free))]
    for i in range(len(free) if os.environ.get("ROUNDS") == "all" else 1):
        names = dict(zip(have, free[i:] + free[:i]))
        new[f"{name} {i}, {' '.join(f'{a}={b}' for a, b in names.items())}"[:180]] = renamed(told, names)     # it is the name of a folder too
stories.STORIES.clear(); stories.STORIES.update(new)
main()
