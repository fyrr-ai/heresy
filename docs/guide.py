"""Writes guide.md: the page from which somebody who has never seen the language learns it. The programs in it are the tested ones of examples/library."""
import pathlib
HERE = pathlib.Path(__file__).resolve().parent
raw, lib = ((HERE.parent / "examples/library" / f).read_text().rstrip() for f in ("raw.each", "library.each"))
HEAD = """# Heresy in one page

You write **what one row is and what a number means**. You never write a join, a `group by`, an incremental filter or a test: which rows a load has
changed, which groups to compute again and the checks of new rows are derived. All `*.each` files are one program; their order does not matter.
What comes out is SQL for DuckDB or, with `--click`, for ClickHouse.

    sin check *.each                       # is every definition sound? Needs no database and takes no time: run it after every edit
    sin sql *.each                         # the SQL behind every table
    sin same old/*.each to new/*.each    # do two versions give the same numbers? If not, the smallest rows that show it
    sin test *.each                        # replay the agreed examples
    sin contract mart.best *.each          # what a table means and why, what must hold, which other tables are made of the same definitions
    sin decisions *.each                   # everything that the program decides and no row could show to be wrong, with its reason
    sin refresh --db=lib.duckdb *.each     # the runner for trials: checks the new rows and brings every table up to date
"""
TAIL = """
- The names after `by` and `where` belong to what is counted or to something it leads to (`member.city`). One table may use numbers of several things.
  `when` picks finished groups and may use the numbers and the names after `by`.
- **A number never travels without its gap.** What uses an `or wait` link is not complete while something waits: show `waiting(fees)` beside it in the same
  table, or publish `complete(...)`, which is empty as long as something waits. A place or a share hangs on its rivals: it needs `waiting(fees) per month` too.
- Two numbers that are combined must leave out the same rows. If only one of them waits, give the other one the same condition: `sum(cost) where loan.eur is not null`.
- Of whole groups you may ask: `fees per month` (the number of the coarser group), `rank(fees) per month`, `previous(fees)` (one period earlier),
  `running(fees) per year`, `trailing(fees, 7)` (the last 7 days).
- A rule about a state names **every** value: `count() where state in ('out') not ('back', 'lost')`. `=`, `!=` and `else` over a state are refused.
  A `counts when` about a kind does the same, with `other` for what nobody has listed: `counts when genre in ('novel', 'poem') not ('manual', other)`.
- A value that may be missing decides nothing by itself: write `x else 'none'`, or ask first: `x is not null and x > 5`. A number that nobody has measured
  is refused: `rate else 1` would turn dollars into euros. Over no rows there is no largest one: `max(stop.minutes)` and `previous(day)` may be missing too.
- Several names after `per` stand in parentheses: `min(day) per (member_id, city)`. Different pairs: `count(distinct (member_id, day))`.
- `since` looks at the day of the row (`time`); another clock is named: `since 2026-03-01 by changed_at counts when ...`. It may end: `until 2027-01-01`.
  Every line `counts when` is one more condition, and all must hold. A dated value replaces the value on those days.
- `-> rate as of day up to 3 days or wait` finds the newest partner that is not later than `day` and not older than that; any other day or time of the row
  may stand there, or `however old`. The last part of the partner's key is that day.
- The average of a level says over what: `avg(copies) at last day per book_id` (one value for each book) or `avg(copies) at every day` (every count there is).
- `now` is the time of the run: `counts when day <= day(now)`. If a source holds the time, say so once: `now = raw.clock.now`.
- A value whose name starts with `_` is a step on the way: `*` leaves it out.
- **Say what must hold.** For every row, inside of `each`: `require fee >= 0 'words'`. For numbers, outside of it: `require fees = paid by month within 0.5 % after 5 days
  'finance counts the same money'`. Compare money with a second source where there is one: no other check finds a payment that was booked twice.
- **Say why.** Behind any definition: `because 'the club reports lent books only' not 'reserved ones'`: the reason, and the other reading that was turned down.
  It is asked for where you decide something that no row can show to be wrong: a number or a day in a rule, a pattern, which of two values comes first (`a else b`), what
  counts. Look into the request and the source before you write it. If neither says it, say that to whoever asked: do not invent a reason.
- **Speak of every column that marks rows** (`is_test`, `deleted_at`, `account_type`): use it, or say in the `source` why it does not matter: `ignores is_gift because '...'`.
  The first load names those that you left out, and shows a first look at every new table: read it, also after you changed something, and go on with `--seen` only if it is right.
- A name means one thing in the whole program. Change the definition, not a copy of it. `check` refuses sums that count something twice, mix currencies,
  add up prices or levels, or average a ratio. A message names the broken rule, why it matters and what to write instead. Read it to the end.
- **Whatever the engine can do can be written** with its name in front: `duck.regexp_extract(note, '[0-9]+')`, `click.quantileExact(0.9)(fee) [EUR]`, any text
  `click\"\"\"{props}['colour']\"\"\"`, and rows of a query: `each x is one k from click\"\"\"select ... from raw.loans ...\"\"\" { k int  y text } { measure ... }`.
  That is for what the language cannot say: no check of sums, keys and gaps reaches into a text. A query answers the same questions as everything else: every table that it reads is a `source` with its columns, a column that it compares with words lists
  them there (`genre kind in ('novel', 'poem') or other`), and the reason behind its columns, or a comment on the line, speaks of every number that
  somebody chose, of every `coalesce`, and of the listed words that a comparison leaves out. The first load shows how many rows each `where` and `join` leaves out. Read those lines: a condition that
  leaves out nothing, or rows only because something is missing, is the usual mistake.
"""
APPROVE = """
## A change

`sin same old/*.each to new/*.each` proves that nothing moved, or shows what did. `sin review [--db=lib.duckdb] old/*.each to new/*.each` is the page for the
approving person: the sentences that changed, the smallest rows on which the numbers differ, what stopped before and goes through now, and how the real numbers move.
`--approve='words'` prints `example`s to keep, and `sin test` replays them for ever. `sin plan old/*.each to new/*.each` says what is built again, and
`sin deploy old/*.each to new/*.each` prints the script that builds it aside, asks every promise, and only then puts it in place.

No checker notices that a request was misread. Let a second agent write the same change without seeing the first one, and compare the two with `same`:
a person is asked only where they differ (see [second-reader.md](second-reader.md)).
"""
def page(approve=True):
    return f"{HEAD}\n## A whole program\n\n```\n{raw}\n\n{lib}\n```\n\n## What the example does not show\n{TAIL}{APPROVE if approve else ''}"
if __name__ == "__main__":
    (HERE / "guide.md").write_text(page()); print(len(page().split()), "words")
