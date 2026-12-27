# Heresy in one page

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

## A whole program

```
days in 'Europe/Prague'                     -- the place whose calendar makes days out of moments, for the whole program

source raw.loans {                          -- a table that somebody else writes
  loan_id    int
  member_id  int
  lender_id  int
  taken_at   time
  due_at     time
  state      state in ('out', 'back', 'lost')    -- what a loan goes through: every rule about it places all values, and another value stops the refresh
  currency   text                          -- a sort of things: `kind in ('book', 'film')`; `... or other`: new ones may come
  fee        decimal [currency]             -- a unit: a fixed one ([EUR], [piece]) or the column that names it
  note       text or null means none        -- a column without `or null` promises a value. If it may be missing, say what that means:
                                            --   `means 0`: it is read as that; `means unknown`: it has not come yet, numbers wait for it;
                                            --   `means none`: there is no such thing. `or ''`: the same for an empty text
  changed_at time
  loaded_at  time
  arrives by loaded_at                      -- how new rows are found; it only grows
}
source raw.stops   { loan_id int  stop_no int  minutes int [minute]  loaded_at time  arrives by loaded_at }
source raw.members { member_id int  city text  changed_at time  loaded_at time  arrives by loaded_at }
source raw.rates   { currency text  day date  eur_per_unit decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
source raw.shelf_counts { book_id int  day date  copies int [piece] at day  loaded_at time  arrives by loaded_at }     -- `at day`: a level

each member is one member_id in raw.members latest by changed_at        -- one row per key; `latest by` picks the valid version
each rate is one currency, day in raw.rates latest by loaded_at

each loan is one loan_id in raw.loans latest by changed_at {
  -> member or missing                      -- one partner, found by its key (names that are the same). Say what happens without it:
  -> rate or wait                           --   `or missing`: there is none; `or wait`: the row waits, and `waiting(...)` counts it;
  lender -> member(lender_id) or missing    --   nothing written: it must exist, checked
  time day                                  -- the day it is counted on: `by day`, `by week`, `by month`, `by year` use it

  day  = day(taken_at)                      -- values of one row. Expressions are SQL: case when, in, between, is null, and, or
  city = member.city else 'unknown'         -- `else` says what stands for a missing partner
  eur  = fee * rate.eur_per_unit            -- units are checked: [currency] * [EUR/currency] = [EUR]
  since 2026-03-01 eur = fee * rate.eur_per_unit * 0.9 because 'the town pays a tenth of every fee since March'     -- another value from that day on, and why

  counts when state in ('out', 'back') not ('lost')        -- a loan that does not count is in no number of loans or their parts
  since 2026-03-01 counts when state in ('back') not ('out', 'lost') because 'the board wants finished loans only' not 'loans that began'     -- one more condition

  minutes    = sum(stop.minutes)            -- a value from its many rows; over no rows a sum and a count are 0, never null
  first_day  = min(day) per member_id       -- over all loans of the member that count: min, max, sum, count ... per
  next_taken = next(taken_at) per member_id by taken_at    -- next, previous, rank, row ... per ... by
  long       = day(due_at) - day(taken_at) > 30 because 'the card allows a month'     -- days can be subtracted; of moments: `hours(due_at - taken_at)`, `minutes`

  require fee >= 0 'a loan never costs less than nothing'  -- a refresh stops when a row breaks it

  measure loans   = count()                 -- a number over many rows: sum, count, count(distinct x), min, max, avg
  measure fees    = sum(eur)
  measure readers = count(distinct member_id) where day = first_day
}

each stop is one loan_id, stop_no in raw.stops, part of loan {       -- rows of a whole: they count when it counts, on its day
  part = loan.eur split by minutes                                   -- the stop's part of the loan's fee; the parts add up to it.
                                                                     -- `sum(loan.eur)` is refused here: once for every stop
  measure stop_minutes = sum(minutes)
  measure stop_fees    = sum(part)
}

each shelf is one book_id, day in raw.shelf_counts latest by loaded_at {
  time day
  measure copies = sum(copies) at last day per book_id     -- a level is not added up over days: the last one of each book
}

each loan_day is one (loan, day) where loan.state in ('out') not ('back', 'lost') and day between day(loan.taken_at) and day(loan.due_at) {
  measure loan_days = count()               -- one row per day of a span
}

measure fee_per_loan = complete(fees / loans)     -- a ratio of totals, right at every level; a division by zero is null

table mart.city_fees  = loans, fees as fees_eur, waiting(fees) as waiting, fee_per_loan by month, city
table mart.big_months = loans, loan_days, stop_minutes by month where city != 'unknown' when loans > 10 because 'fewer say nothing'     -- `where` picks rows, `when` groups
table mart.best       = fees, fees / (fees per month) as share, rank(fees) per month as place, previous(complete(fees)) as month_before,
    waiting(fees) as waiting, waiting(fees) per month as waiting_in_month by month, city when place <= 3 because 'three cities get a prize'     -- who is third while a rival waits?
table mart.loans      = *, lender.city else '?' as lender_city of each loan     -- one row per loan
```

## What the example does not show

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
  `click"""{props}['colour']"""`, and rows of a query: `each x is one k from click"""select ... from raw.loans ...""" { k int  y text } { measure ... }`.
  That is for what the language cannot say: no check of sums, keys and gaps reaches into a text. A query answers the same questions as everything else: every table that it reads is a `source` with its columns, a column that it compares with words lists
  them there (`genre kind in ('novel', 'poem') or other`), and the reason behind its columns, or a comment on the line, speaks of every number that
  somebody chose, of every `coalesce`, and of the listed words that a comparison leaves out. The first load shows how many rows each `where` and `join` leaves out. Read those lines: a condition that
  leaves out nothing, or rows only because something is missing, is the usual mistake.

## A change

`sin same old/*.each to new/*.each` proves that nothing moved, or shows what did. `sin review [--db=lib.duckdb] old/*.each to new/*.each` is the page for the
approving person: the sentences that changed, the smallest rows on which the numbers differ, what stopped before and goes through now, and how the real numbers move.
`--approve='words'` prints `example`s to keep, and `sin test` replays them for ever. `sin plan old/*.each to new/*.each` says what is built again, and
`sin deploy old/*.each to new/*.each` prints the script that builds it aside, asks every promise, and only then puts it in place.

No checker notices that a request was misread. Let a second agent write the same change without seeing the first one, and compare the two with `same`:
a person is asked only where they differ (see [second-reader.md](second-reader.md)).
