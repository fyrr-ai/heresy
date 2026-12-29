# How it works

`sin` is a bounded model checker. TLC, the one that comes with TLA+, takes a specification and visits every state that it allows,
up to a bound that somebody sets. `sin` does that with a dbt model: it picks values from the SQL and the tests, and visits every state that a few
steps lead to with them from an ordinary day, and a sample of those that are further. Nobody has to write a specification, because a dbt project
already is one:

| TLA+ | dbt |
| --- | --- |
| A state | A few rows in each of the tables that a model reads |
| The first states | Ordinary days, with one row in each table |
| The steps | A row arrives, changes or goes away |
| The assumptions | The tests on the tables that the model reads |
| The invariants | The tests on the model, and four things that need no test |
| A trace | What happened to the data until something broke |
| TLC | DuckDB, with all states at once |

## Which databases it tries

**The tables.** `sin` makes up what is in the tables that a model reads. If two of them have an ancestor in common, they
know something about each other, so both are computed from their own SQL, down to tables that have nothing in common. If
something breaks, `sin` tries again and computes everything from the sources. Only what the sources can lead to is a finding.

**The first databases** are ordinary days: one row in each table, the joins find a partner, all tests pass, and the model
returns something that it would not return without them. There are up to twelve of them, with different values. No text in them is empty, or one
that the SQL only rules out, as `status <> 'deleted'` does.

**The steps** are what can happen to data. For every row that is there:

| Step | |
| --- | --- |
| A row arrives | The same again, with a key of its own if a test asks for that. Or another one for the same partner. Or one that has nothing in common with the others. The first two also with another value in one column |
| A row changes | In one column |
| A row goes away | |
| A version ends and the next one begins | In a snapshot |

Where a later run goes by a date, a row can also arrive or change and be the newest one. Two of them also arrive further and further
apart, up to a little more than the SQL looks back.

**The values** are those that can matter to this SQL: what it compares a column with and the values just below and above,
texts that fit its patterns, dates on both sides of a limit, for joined columns the same values on both sides, and NULL
if no test forbids it. Where the SQL gives a hint, there is also what hardly any row has: a leap day, half a cent. A field
of a struct, a list or a JSON text that the SQL looks at counts as a column. If two versions are compared, what only one of
them mentions comes first, and an amount can also be 1.1. A floating point number cannot hold that, so it shows where two ways to round part.
That makes up to 48 values for a column, and up to 72 more that the steps leave out. A column that the SQL never looks at has one value
everywhere.

**How far it goes.** First all databases that are one step away, then all that are two steps away, as long as a whole round
fits into 60,000 databases and into the time. The report says how far that was: `all that are within 2 steps of an ordinary day`. The rest is a
sample, drawn by lot but the same in every run: databases that are up to six steps away, and these four kinds.

- **A second customer** is many steps away. `rank() over (partition by country)` and `rank() over ()` only differ if there are two
  countries, each with a customer who has an order of their own with barrels of its own. So some databases get a second set
  of rows, or a third: some values are those of the first set, some are not.
- **Rows that take a branch.** A `case when` with five conditions is true only if five columns have the right value at the same time, and
  no single step leads there. So DuckDB looks at a row for each of the values and at 10,000 more drawn by lot, without running the model, and
  those that take the branch with the fewest changes become databases. `sin` looks in the same way for the rows that a test asks about, and for those
  for which two versions compute something else.
- **What belongs together.** An order without its lines is one that no report counts yet. Where a later run goes by a date, an order also arrives with
  all its lines at once, and with all but one of them, which comes after the run.
- **Many rows.** Three rows say nothing about `limit 30`. Where the SQL counts rows, as in `limit 30`, `count(*) >= 5` or
  `rows between 6 preceding and current row`, some databases have that many rows or one more, up to 101. The report says so:
  `and some of up to 32 rows`. If even an ordinary day needs three rows, because the model returns nothing for two, all three change at once as
  well: `in every row of raw.rentals, fee is NULL instead of 1.00`.

So `all that are within 2 steps` means: every database that these steps and these 48 values lead to. The values are chosen by
rules that we wrote, from the SQL and the tests. Nothing proves that no other value matters.

**The assumptions.** `dbt build` does not build a model if a test before it has failed, so the model never sees such data.
`sin` leaves these databases out, and everything that only they could lead to. That holds for tests with severity `error`. A
test that only warns forbids nothing, and neither does one with `limit: 0`, which never fails. Where it is certain what a test says about the source, `sin` knows that beforehand: if a
staging model only renames the columns of a table and its `id` is unique, then the `id` of the table is unique as well. And what is
drawn by lot keeps away from what the tests have thrown out again and again.

## All of them at once

A query on a tiny database takes DuckDB milliseconds. For 60,000 databases that would be minutes. So all of them lie in the
same tables, each row with the number of its database, and the SQL runs once:

```sql
select w.w, q.*
from worlds w, lateral (
    -- the model as dbt compiled it, but every table is only what it contains in this world
    select ... from (select * from orders where orders.w = w.w) ...
) q
```

DuckDB turns this into joins, and a million databases take it seconds. The idea is from research on uncertain data
([Antova, Koch and Olteanu, 2007](https://doi.org/10.1145/1247480.1247559)).

Does the SQL still mean the same? `sin` does not take that for granted. Every example that you see was computed a second
time, with nothing but its own rows. So were eight more databases of every model, drawn by lot. If one of them
gives something else, the model is not checked, and the report says so. There is one exception. If the order of the rows decides, DuckDB can give
one result to a database alone and another one to the same database among others, and then you see these two. And the tests of this repository let the real dbt build
such databases one by one, and compare every row.

## What it checks

**Your tests.** Each one runs in every database, with the SQL that dbt compiled for it. A test on a staging model often
fails exactly when the raw table breaks the same rule. That is its job, so it counts as ✓, and the report says what it watches. It is a question if
your project itself says that the rule is not true of the raw table: a test there asks for it only `where status = 'done'`, or the table has another
key, and the value may well be there twice as long as the model does not take both rows.

**The order of the rows.** The model runs again with the rows of every table turned around, and 2,000 databases also in two orders drawn by
lot. The parts of a `union all` change places as well, except before a `limit` without an order: there DuckDB
[promises](https://duckdb.org/docs/stable/sql/dialect/order_preservation) to read them as you wrote them. A `row_number()` with ties, a `limit` without an order and `any_value` give themselves away. A sum of floating point numbers
that differs only behind the twelfth digit does not.

**Sums.** If a column adds up or counts something from a table that was joined, `sin` follows which rows can go into it. In no database
may the sum be larger than everything that there is to add up. If it is, a join has repeated a row.

- The order in the SQL tells a mistake from a lookup. In `orders join payments` an order that is there twice is a `?`. In
  `orders join products` a price that many orders look up is a `·`: right for a price, wrong for a total.
- An average is not looked at, and neither is `count(*)`, which counts whatever the join gives.
- If the SQL of a column is too tangled to follow, the report names the column.

**`inf` and `nan`**, which DuckDB gives if `/` divides by zero. `//` and `%` stop the run then, and the report says that too.

**Later runs of incremental models.** The table is right today. Then something happens to the data, and `dbt run` runs the
later SQL with the statements that dbt-duckdb sends for `append`, `delete+insert` or `merge`. Is the table now what
a full refresh gives? [Everything on this list](reference.md#later-runs) is tried alone, and two at a time where each of them
alone does no harm. What goes wrong although nothing happens is blamed on nothing else.

Why the full refresh? Because that is what dbt promises: the same table, only faster. Some tables are meant to be more than that, an archive of
rows that the source has thrown away long ago. So a deleted row is never more than a `·`.

One run is enough. The table before it is a right one, whatever has led there. So if no run spoils a right table, the
next hundred do not either. That holds as long as the table is all that a run knows about the runs before it, and as long as the
models before it are right as well. `sin` takes both for granted, and says so where the second one matters: `as long as orders is too`. What a run makes
of a table that is wrong already is not tried. So if you can live with a row that is left over, look yourself at what the next runs do to it. We also wrote
ten ways to load a table [in TLA+](../evidence/tla/Kiosk.tla). There TLC goes through any number of runs, with any number of harmless
events between them, and the table is right after each run. And it says the same as `sin` about what does harm.

**An earlier version** (`--against`) **or a second author** (`sin same`). Both versions run on the same databases, and
the report shows where they differ. If only made-up contents of the models before them show it, and no database of the
sources, then it says that too. Sometimes both give the same everywhere, but one of the `with` that both have differs in some databases already. Then
the search goes on from those, because a row more can be all that is missing until it shows.

**What it did not reach.** `sin` looks for conditions after `when`, in `if(…)` and in `filter (where …)` that no row of any database gets past. It takes
each of them out of the SQL and runs the model again. If every database gives the same result, the report names the line. Either no row can
ever get there, or `sin` did not find the rows for it. TLC calls this coverage. Two kinds of conditions are not told: one that rows do get past although it
changes nothing, as in `case when paid then amount else amount end`, and one after `where`, `having` or `on`. There `sin mutate` shows which
ones no test would miss.

**Your tests themselves** (`sin mutate`). Mistakes are planted into the SQL, one at a time. If the result changes and no test
fails, nobody would notice.

**When two results are the same.** If they have the same rows, each as many times, in any order. `sin` compares the number of the rows and
the sum of a hash of 64 bits of each of them. Whole numbers and decimals have to be equal, and `5.00` is `5`. Floating point numbers are
compared to the twelfth digit, because the last ones depend on the order in which DuckDB adds, and what is closer to zero than
0.000000001 counts as zero.

## ✗ or ?

If something breaks, `sin` asks what all these databases have in common. It tries promises that somebody could make: this key
is unique, this column is never NULL, every order has a customer, a status is one of those, an end is not before its start, the settings never have
two rows.
Then it puts the promise on trial: it repairs the databases that failed until they keep it, and runs the SQL again. A promise that
does not help is not told. One that is told was enough in all databases that were tried, so `would hold if` is no proof either.

- If such promises are all that is missing, the finding is a **?**, and the report says `would hold if`. You know whether that
  is true. If it is, write it down as a test, and dbt watches it from now on. If it is not, the SQL is wrong.
- If it breaks although all these promises are kept, it is a **✗**: `sin` knows nothing that somebody could promise and that would
  save it. Then the SQL is wrong, or the test is, or there is something about your data that nobody has written down.
- If the order of the rows decides, only a promise that gives each row a place of its own is told, as `no two rows of raw.events agree in
  customer_id, seen_at`. If you cannot make it, or if there is none, the SQL needs one more column in its `order by`.
- What nobody promised to anybody is never more than a **?**: the order of the rows, a sum that counts twice, a division by zero, a
  test in SQL of its own. So is what only databases with many rows show.

For later runs, `✗` is what has to work in any case: nothing happens, a day goes by, a newer row arrives. Whether a table was ever empty,
and whether rows come late, change or disappear, is something that you know, so it is a `?` until [you say so](reference.md#what-never-happens).

## What ✓ does not say

`✓` means: in all of these databases. It is no proof for tables of any size. TLC and Alloy live from the same bargain, which is
known as the small scope hypothesis: most mistakes show in a small example. A mistake can hide

- where it takes more rows, or more steps at once, than `sin` came to,
- behind a value that neither the SQL nor a test gives a hint of. Conditions that `sin` never reached are named in the report. Three things have no
  hint at all: a key that is put together, where `a-b` and `c` give the same as `a` and `b-c`, a number like `1e-310`, and a text that is no JSON,
- in a wrong number that no test, no later run, no repeated row and no second version contradicts. `sin` does not know what
  you meant. [A second author](two-agents.md) helps with that,
- behind data that a test forbids. `dbt build` stops there. `dbt run` does not,
- in another engine. For [ClickHouse](clickhouse.md) the checker runs a translation on DuckDB. A difference between
  the two engines can hide a mistake or give a false alarm.

And `sin` itself can be wrong. [How we watch it](../evidence/README.md)

## Fine print

- DuckDB runs without access to files or the network while it runs your SQL. Before that it reads your seeds and the files that
  your models name, to learn their columns.
- The clock stands still at 2026-03-02 12:00 UTC. If a later run asks what time it is, the run before it was at noon of the day
  before. If the SQL asks the clock and says anything about a month, a quarter or a year, the two days are 2028-12-31 and 2029-01-01, so that
  a year ends between the runs. A model with `random()` or `uuid()` in it is not checked.
- The time zone is UTC as well. If your dbt runs in another one, `cast(seen_at as date)` of a `timestamptz` can be another day there.
- If your models read sources, a seed is a list that somebody wrote, and it keeps its rows. If there are no sources, the seeds stand for them, and
  their rows are made up. `meta: {heresy: {fixed: true}}` or `false` next to a seed says otherwise.
- A snapshot is the history of a table: of each key there is one version at a time, each of them ends where the next one starts, and the last one has
  no end. With `hard_deletes: invalidate` it may have one, and with `dbt_valid_to_current` it has that date.
- Two sources that stand for the same table are one table, and the tests of both count.
- With the same `--states` and enough time, every run gives the same answer. A model gets about ten seconds, and about ten more if something
  breaks and everything is computed again from the sources. On a slow machine fewer databases fit into that, so a rare mistake can be missed
  there. The report says how many there were, and `--seconds` gives each model more time. On Linux, the time in which `sin` and DuckDB wait for
  other programs does not count. Elsewhere a busy machine is a slow one.
