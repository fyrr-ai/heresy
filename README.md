<p align="center">
  <img src="docs/assets/banner.png" alt="HERESY in dripping green letters over a lake of glowing slime at night. In front of the moon stands NULL, a green mutant janitor in purple overalls with a slimy mop. A blue barrel with the logo of Snowflake and a red one with the logo of Databricks leak into the lake, and a rubber duck with three eyes swims past.">
</p>

<p align="center">
  <a href="#how-it-works">How it works</a> ·
  <a href="#who-notices">Who notices?</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#the-seven-deadly-sins-of-sql">Seven sins</a> ·
  <a href="#change-it-without-fear">Proofs</a> ·
  <a href="#let-two-agents-sin">Two agents</a> ·
  <a href="#the-whole-language-on-one-page">The language</a> ·
  <a href="#what-it-cannot-do">Limits</a> ·
  <a href="#questions">Questions</a>
</p>

Heresy is an experimental language that compiles to SQL. It is to SQL what TypeScript is to JavaScript:
the compiler finds mistakes before the query runs.

Agents write the SQL now and nobody reads it any more, so the compiler has to. We put 20 mistakes into
the same small project. SQL caught none of them, dbt caught 6 with 43 tests, and Heresy caught
[18](#who-notices) without a test. Of 100 real mistakes from public projects, Heresy would have caught
34 to 45 and the usual dbt tests 18 to 21.

![A terminal. SQL says that an order of 100 euros was 400. The same mistake in Heresy is refused with the reason and three ways to fix it, and a green mutant says NOPE. Then the right program prints a table where one order waits for its exchange rate. At the end a change is proven to keep every number the same, and the mutant puts on glasses and says Q.E.D.](docs/assets/demo.gif)

Real output. The typing and the colours are faked, the errors are not.
[How it was recorded](docs/art/demo.py).

## How it works

<table>
  <tr>
    <td align="center" width="33%"><img width="170" src="docs/assets/agent.png" alt="A purple octopus with a wild look writes with three pencils at once and holds up a sheet that says .each."></td>
    <td align="center" width="33%"><img width="170" src="docs/assets/null-nope.png" alt="A green mutant with a mop gives a paper back. It is stamped NOPE."></td>
    <td align="center" width="33%"><img width="157" src="docs/assets/duck.png" alt="A rubber duck with three eyes swims in slime and holds a sheet in its beak. It says SQL."></td>
  </tr>
  <tr>
    <td valign="top"><b>1. Your agent describes the data.</b> What one row is, what a number means, and what to do when something is missing. No joins, no <code>group by</code>.</td>
    <td valign="top"><b>2. The compiler reads it, so you do not have to.</b> Would a number count something twice, mix units or lose rows? Then it says no, why, and how to fix it.</td>
    <td valign="top"><b>3. Plain SQL comes out.</b> For DuckDB or ClickHouse. You run it where you run SQL today. No server, no new engine, and nothing connects to your warehouse.</td>
  </tr>
</table>

One thing is left for you, because no machine can know it: whether `revenue = sum(eur)` is what you
call revenue. That is one line per number, not eighty lines of joins. When your agent picks a limit or a
date, it has to write down why, and `sin decisions` prints all of that on one page.

## Who notices?

We built the same three reports in SQL, dbt and Heresy. Then we made 20 mistakes in each of them, one at a
time, and looked who complains.

![20 mistakes as 20 little monsters in three rows. In the row of SQL all 20 grin and walk away. In the row of dbt with its 43 tests 6 are stuck in green slime and 14 walk away. In the row of Heresy, which has no test, 18 are stuck and 2 walk away.](docs/assets/caught.png)

dbt runs the same SQL with all of its built-in tests. Of the 18 that Heresy caught, 13 did not compile and
5 stopped the deploy script before it touched a table. Two got through everywhere: the source switched from
euros to cents, and orders were counted on the wrong day. [All 20 mistakes](bench/README.md)

We picked these mistakes ourselves, and we wrote all the tests. In real projects people forget to write them.
So we took 100 bug fixes from public projects, and the compiler was finished before we read them. The usual
dbt tests would have caught 18 to 21 of the mistakes, but the right test was there only 7 times. Heresy would
have caught 34 to 45 without a test. [How we counted](bench/README.md#100-real-bug-fixes)

Catching old mistakes does not prove that agents make fewer new ones, so we tested that too. Two AI models
wrote the same 24 reports in dbt and in Heresy, each about something that a public project had once got wrong.
In dbt 16 of the 48 were wrong and nothing complained, in Heresy 12. In dbt with
[a page of 13 questions](bench/questions.md) it was 11. Differences this small can be chance, so we cannot
say yet that agents make fewer mistakes in Heresy. [How we tested](bench/README.md#144-new-reports)

A dbt test checks data, not code. It needs a real database where the model is already built, and it fails
only when the mistake shows in the data. `sin check` reads the files and needs no database. An agent tries,
reads the error and tries again, so every wait counts many times. We changed one line in a project of 900
models:

![Bars for the time until the answer is there. Heresy with sin check takes 0.07 seconds, and a purple octopus is wide awake. dbt 2.0 with dbt build --select takes 2.5 seconds, and the octopus is asleep. dbt 1.12 takes 4.8 seconds, and it snores.](docs/assets/speed.png)

Building all 900 takes 5.3 s with Heresy, 15 s with dbt 2.0 and 76 s with dbt 1.12.
[How we measured](bench/README.md#speed)

## Meet NULL

<img align="right" width="170" src="docs/assets/null.png" alt="NULL, a lumpy green mutant with one big and one small eye, gives a thumbs up.">

NULL was a data janitor. One night there was a wet floor, a `LEFT JOIN` and an open barrel of
undocumented SQL. What climbed out was green, furious and allergic to wrong numbers. NULL now reads
every program before it becomes SQL. Somebody has to.

## Quick start

Slime Inc. sells slime by the barrel. Its data looks like yours: one order was exported twice, one
customer is in no table, and one dollar rate has not arrived yet.

You need [Rust](https://rustup.rs) 1.88 or later and [DuckDB](https://duckdb.org) 2.0 or later.

```sh
git clone https://github.com/fyrr-ai/heresy && cd heresy
cargo install --path .                # installs one command: sin
cd examples/slime
duckdb slime.duckdb < data.sql
```

First ask in SQL. This is [the query everybody writes](examples/slime/usual.sql):

```sh
duckdb slime.duckdb < usual.sql
```

<!-- run: cd examples/slime && duckdb slime.duckdb < data.sql && duckdb slime.duckdb < usual.sql -->
```text
┌────────────┬─────────┬────────┬───────────────┬────────┐
│    day     │ country │ orders │    revenue    │ litres │
│    date    │ varchar │ int64  │ decimal(38,8) │ int128 │
├────────────┼─────────┼────────┼───────────────┼────────┤
│ 2026-10-30 │ CZ      │      4 │  400.00000000 │    500 │
│ 2026-10-30 │ DE      │      1 │   90.00000000 │    200 │
│ 2026-10-31 │ CZ      │      1 │          NULL │    100 │
│ 2026-10-31 │ NULL    │      1 │   40.00000000 │     80 │
└────────────┴─────────┴────────┴───────────────┴────────┘
```

On October 30 one customer from CZ bought 250 litres for 100 €. SQL says 4 orders, 400 € and
500 litres, and it is sure to eight decimal places.

Now ask in Heresy. This is the whole program, next to
[a description of the five source tables](examples/slime/raw.each):

<!-- file: examples/slime/slime.each -->
```sql
days in 'UTC'

each customer is one customer_id in raw.customers
each rate     is one currency, day in raw.rates

each order is one order_id in raw.orders latest by updated_at {
  -> customer or missing                 -- no customer? The order still counts
  -> rate or wait                        -- no rate yet? It waits, and you see that it waits
  time day
  counts when status in ('paid', 'shipped') not ('cancelled')

  day     = day(ordered_at)
  country = customer.country else 'unknown'
  eur     = amount * rate.eur_per_unit   -- [currency] * [EUR/currency] = [EUR]

  measure orders  = count()
  measure revenue = sum(eur)
}

each barrel is one order_id, barrel_no in raw.barrels, part of order {
  measure litres = sum(litres)
}

each shelf is one goo, day in raw.stock {
  time day
  measure stock = sum(litres) at last day per goo
}

table mart.daily = orders, revenue, waiting(revenue) as waiting, litres by day, country
table mart.goo   = stock by goo
```

```sh
sin check *.each                      # fine: 5 kinds of rows, 4 numbers, 2 outputs
sin sql *.each | duckdb slime.duckdb
```

<!-- mart.daily -->
| day | country | orders | revenue | waiting | litres | What happened |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| Oct&nbsp;30 | CZ | 1 | 100 | 0 | 250 | Exported twice, two barrels, counted once. |
| Oct&nbsp;30 | DE | 1 | 90 | 0 | 200 | 100 dollars at the rate of that day. The cancelled order is not here. |
| Oct&nbsp;31 | CZ | 1 | 0 | 1 | 100 | No dollar rate yet. The order waits, and the table says so. |
| Oct&nbsp;31 | unknown | 1 | 40 | 0 | 80 | Nobody knows customer 99. The money is real anyway. |

Both files have 44 lines, and 77 lines of SQL come out. You may read them, but you no longer have to.
`sin` never connects to your warehouse, you run what it prints. For ClickHouse add `--click`.

## Let your agent sin

An agent writes wrong SQL exactly as fast as right SQL. It repairs it the same way:

```text
you    Why has our revenue doubled?
agent  You're absolutely right! I joined the payments twice. Fixed!
you    Now it is zero.
agent  You're absolutely right!
```

Here it may sin as much as it likes. The compiler catches what it can, says why, and waits for the next
try. You only see what is left. Paste this:

```text
Write my data transformations in Heresy instead of SQL. First read
https://raw.githubusercontent.com/fyrr-ai/heresy/main/docs/guide.md, it
teaches the language. Run `sin check` after every edit. When it refuses, read
`why` and `fix` and repair the cause. When it wants a reason and I gave you
none, ask me and do not make one up. When you change something that exists,
show me what `sin same` says.
```

## The seven deadly sins of SQL

SQL commits every one of them without a word. Heresy refuses every one of them and tells you why.

<!-- sins -->
| Sin | What it did | SQL says | The truth | Why Heresy says no |
| --- | --- | ---: | ---: | --- |
| <img width="78" src="docs/assets/sins/gluttony.png" alt="An orange blob with a whole barrel in its mouth."><br>[**Gluttony**](examples/sins/gluttony.each) | Served the order again with every barrel | [200 €](examples/sins/gluttony.sql) | 100 € | the sum would count it once for every `barrel` |
| <img width="78" src="docs/assets/sins/lust.png" alt="A pink blob with hearts in its eyes."><br>[**Lust**](examples/sins/lust.each) | Put euros and dollars into one bed | [200](examples/sins/lust.sql) | 200 what? | 10 dollars and 10 crowns are not 20 of anything |
| <img width="78" src="docs/assets/sins/greed.png" alt="A yellow blob holds up two barrels and grins."><br>[**Greed**](examples/sins/greed.each) | Added up the stock of two days | [20 barrels](examples/sins/greed.sql) | 10 barrels | a sum over several days counts the same pieces again |
| <img width="78" src="docs/assets/sins/sloth.png" alt="A blue puddle that has almost fallen asleep."><br>[**Sloth**](examples/sins/sloth.each) | Joined left and never asked who has no partner | [1 order](examples/sins/sloth.sql) | 1 or 2, ask | a row without a partner would silently fail the condition |
| <img width="78" src="docs/assets/sins/wrath.png" alt="A red blob with horns, fists and clenched teeth."><br>[**Wrath**](examples/sins/wrath.each) | Took the average of averages | [5.50 €/l](examples/sins/wrath.sql) | 1.01 €/l | a day with one order would weigh as much as a day with a thousand |
| <img width="78" src="docs/assets/sins/envy.png" alt="A green blob whose eyes stand on stalks and look at somebody else."><br>[**Envy**](examples/sins/envy.each) | Divided by rows that belong to somebody else | [50 €](examples/sins/envy.sql) | 100 € | the two numbers are made of different rows |
| <img width="78" src="docs/assets/sins/pride.png" alt="A purple blob with a crown, its eyes closed."><br>[**Pride**](examples/sins/pride.each) | Published a number that was not finished | [100 €](examples/sins/pride.sql) | nobody knows yet | a number that is not complete yet looks like any other number |

NULL is rude but helpful. Every refusal says where, why and how to fix it:

<!-- run 1: cd examples/sins && sin check gluttony.each -->
```text
error[repeated]: this contains a value of `order`, and one `order` has many `barrel`
  gluttony.each:7:25
  |   measure revenue = sum(order.eur)
  |                         ^^^^^^^^^
  why: the sum would count it once for every `barrel`
  fix: if it is an amount of the order: define the number in `each order`
  fix: if it is a price or a rate: say so where it is described, for example `[EUR/piece]`
  fix: if every barrel has it in full: `[EUR/barrel]`
```

## How does it know?

<img align="right" width="157" src="docs/assets/rat.png" alt="A shabby rat with a torn ear holds a sheet that says ON. Somebody has bitten off a corner.">

Nobody writes a join or a `group by` here, so nobody can write a wrong one. The compiler follows
three things through the whole program, the way other compilers follow types:

- **Keys.** A link leads to one partner, found by its whole key. It cannot multiply rows,
  and there is no `ON` that a rat could eat.
- **Units.** `[currency] * [EUR/currency] = [EUR]`. Euros never meet dollars in a sum, and a stock
  level never adds up over days.
- **Gaps.** A row without its partner is `missing` or has to `wait`. You say which. The row is never
  dropped, and the table has to show what waits.

`sin describe *.each` prints what it knows: every name with its type, its unit and how it adds up.
`sin contract mart.daily *.each` prints what one table means and what it is made of.

## Do not trust the source either

<img align="right" width="134" src="docs/assets/source.png" alt="Slime runs out of a rusty pipe. Two eyes look out of the dark behind it.">

You never know what lives in a source. Every line of a `source` is a promise, and one key that comes
twice ruins the best program. `sin deploy` prints a script that first asks the sources whether they
keep their promises, then builds every table aside, and only then puts them in place:

```sh
sin deploy *.each | duckdb -bail slime.duckdb | tail -8
```

<!-- run: cd examples/slime && duckdb slime.duckdb < data.sql && sin deploy *.each | duckdb -bail slime.duckdb | tail -8 -->
```text
┌───────────────────────────────────────────────────┐
│                       says                        │
│                      varchar                      │
├───────────────────────────────────────────────────┤
│ mart.daily: 4 rows, from 2026-10-30 to 2026-10-31 │
│ mart.goo: 1 rows                                  │
│   1 of 5 rows of order do not count               │
└───────────────────────────────────────────────────┘
```

The last thing it prints is a first look at the new tables. It also says in how many rows a column is
empty and, from ten rows up, which condition no row meets. Read it before somebody uses the tables.

Now let a source lie. Customer 1 is suddenly there twice:

```sh
duckdb slime.duckdb "insert into raw.customers values (1, 'DE')"
sin deploy *.each | duckdb -bail slime.duckdb > /dev/null
```

<!-- run 1: cd examples/slime && duckdb slime.duckdb < data.sql && sin deploy *.each | duckdb -bail slime.duckdb > /dev/null && duckdb slime.duckdb "insert into raw.customers values (1, 'DE')" && sin deploy *.each | duckdb -bail slime.duckdb > /dev/null -->
```text
Invalid Input Error: raw.customers has several rows for one customer
```

The script stopped, and everybody still reads the old `mart.daily`. Without the question DE would
have made 190 € on October 30 instead of 90 €.

## Change it without fear

<img align="right" width="170" src="docs/assets/null-proof.png" alt="NULL wears round glasses and raises one finger.">

Will the numbers move? That is a question for a proof, not for a prayer.

```sh
cp -r ../slime ../before              # then change something in slime.each
sin same ../before/*.each to *.each
```

<!-- same -->
| You change | `sin same` says |
| --- | --- |
| `sum(eur)` to `sum(eur) where not (status = 'cancelled')` | the same numbers, proven for every database that keeps the promises |
| the order of a list, or a formula into two steps | the same by definition |
| `in ('paid', 'shipped') not ('cancelled')` to `in ('shipped') not ('paid', 'cancelled')` | other numbers, and the smallest data that shows it: |

```text
other numbers in mart.daily
for example
    raw.orders  ordered_at 2026-03-10 12:00 · currency EUR · amount 100 · status paid
    mart.daily  2026-03-10, unknown: orders 1 · revenue 0 · waiting 1 · litres 0 → no row
```

One order is enough to see what broke. For the proof you need [Z3](https://github.com/Z3Prover/z3). The
example comes from thousands of tiny databases that `sin` makes up and runs in your local `duckdb`. If
neither decides it, you read `tried and not proven`. The command ends with 0 if it is proven, with 1 if it
was only tried and with 2 if the numbers move, so it fits into CI. `sin review` prints the same for a pull
request: the sentences that changed and what they do.

## Let two agents sin

<img align="right" width="240" src="docs/assets/authors.png" alt="A purple and an orange octopus each hold up a page of their own. A wall stands between them.">

The compiler does not know what you meant. One agent counts a sale on the day of the order, another one
on the day of its last change, and both programs compile. So give the task to two agents, best from two
different makers, and show neither of them what the other one writes. Tell both how the tables and
columns are called. Then compare:

```sh
sin same one/*.each to other/*.each
```

<!-- run 2: cp -r examples/slime one && cp -r examples/slime other && sed -i.bak 's/day(ordered_at)/day(updated_at)/' other/slime.each && sin same one/*.each to other/*.each -->
```text
other numbers in mart.daily
for example
    raw.orders  ordered_at 2026-03-10 12:00 · currency EUR · amount 100 · status paid · updated_at 2026-04-22 08:00
    mart.daily  2026-03-10, unknown: orders 1 · revenue 0 · waiting 1 · litres 0 → no row
                2026-04-22, unknown: no row → orders 1 · revenue 0 · waiting 1 · litres 0
```

You need no SQL to say whether this order belongs to March or to April. Everybody [above](#who-notices)
missed the same mistake.

Five AI models wrote the same 24 changes, and 9 of the 120 programs were wrong. We compared each of these
with the programs of the other four models, and 30 of the 36 comparisons noticed it. Right programs were
questioned in vain in 30 of 444 comparisons. [How we counted](bench/README.md#two-authors)

It costs a second agent, and two agents can still make the same mistake. It works in dbt as well: of the 24
reports above, only 2 were wrong in the same way from both models. But finished tables differ only if the
rows of today show the mistake. `sin same` makes up rows that do.

## The whole language on one page

[tour.each](examples/tour/tour.each) compiles, and `sin test` replays the example at its end. The details
are in [the reference](docs/reference.md), and agents learn from [the guide](docs/guide.md).

<details>
<summary>Show the page</summary>

<!-- file: examples/tour/tour.each -->
```sql
-- The whole language on one page. It compiles.
days in 'Europe/Prague'                       -- whose calendar turns moments into days

-- 1. What other systems write. Every line is a promise.
source raw.orders {
  order_id     int
  customer_id  int
  seller_id    int or null means none         -- without `or null` a value is promised
  ordered_at   time                           -- a moment, in UTC
  currency     text
  amount       decimal [currency]             -- a unit: [EUR], or the column that names it
  status       state in ('paid', 'shipped', 'cancelled')                  -- a closed list
  note         text or '' means none          -- an empty text is no text
  updated_at   time
  ignores is_gift because 'somebody paid for the gift as well'   -- it marks rows: use it or say why not
}
source raw.barrels { order_id int  barrel_no int  goo text  litres int [litre] }
source raw.people  { person_id int  country text  updated_at time }
source raw.rates   { currency text  day date  eur_per_unit decimal [EUR/currency] }
source raw.stock   { goo text  day date  litres int [litre] at day }      -- a level, not a flow

-- 2. What one row is. There are no joins: a link leads to one partner, found by its key.
each person is one person_id in raw.people latest by updated_at           -- the newest version
each rate   is one currency, day in raw.rates

each order is one order_id in raw.orders latest by updated_at {
  -- And if there is none? The row still counts (missing) or it waits (wait).
  -- If you say nothing, there must be one.
  customer -> person(customer_id) or missing
  seller   -> person(seller_id) or missing
  -> rate or wait

  time day                                    -- the day it counts on
  counts when status in ('paid', 'shipped') not ('cancelled')

  day     = day(ordered_at)                   -- values of one row, written like in SQL
  country = customer.country else 'unknown'   -- `else` stands for the missing partner
  eur     = amount * rate.eur_per_unit        -- [currency] * [EUR/currency] = [EUR]
  since 2026-11-01 eur = amount * rate.eur_per_unit * 0.9      -- another rule from that day on
    because 'the bank keeps a tenth since November' not 'our prices went down'  -- who picks a number says why
  volume  = sum(barrel.litres)                -- from its many rows
  first   = min(day) per customer_id          -- among its siblings: next, previous, rank ...
  require amount >= 0 'nobody gets paid for taking our slime'

  measure orders    = count()                 -- a number over many rows
  measure revenue   = sum(eur)
  measure newcomers = count(distinct customer_id) where day = first
}

each barrel is one order_id, barrel_no in raw.barrels, part of order {    -- counts with its order
  share = order.eur split by litres           -- its part of the money
  measure litres_sold = sum(litres)
  measure goo_revenue = sum(share)            -- sum(order.eur) would be gluttony
}

each shelf is one goo, day in raw.stock {
  time day
  measure stock = sum(litres) at last day per goo             -- a level never adds up over days
}

-- 3. What a number means when it is made of others. It is divided last, so it is right for
--    a day and for a year. `complete`: empty as long as something waits.
measure average_order = complete(revenue / orders)

-- 4. Who wants to see it.
table mart.months = orders, revenue, waiting(revenue) as waiting, average_order by month, country
table mart.goo    = complete(goo_revenue) as revenue by month, goo when litres_sold > 100
  because 'below 100 litres a month it is only a leak'
table mart.pace   = running(complete(revenue)) per month as so_far by day
table mart.orders = *, seller.country else '?' as seller_country of each order  -- rows, not groups
panel 'Stock'     = stock by day, goo
alert 'Rates are late' = waiting(revenue) as waiting by day when waiting(revenue) > 20
  because 'up to 20 orders a day wait for the evening rates'

-- 5. What you agreed on. `sin test` replays it for ever.
example 'an order without a rate waits' {
  given raw.orders  order_id 1, customer_id 1, currency 'USD', amount 10, status 'paid',
                    ordered_at '2026-10-31 12:00', updated_at '2026-10-31 12:00'
  then  mart.months  month 2026-10-01, country 'unknown', orders 1, revenue 0, waiting 1
}
```

</details>

## What it cannot do

<img align="right" width="118" src="docs/assets/floor.png" alt="A yellow sign stands in a puddle of slime. It says WET FLOOR.">

NULL has not mopped here yet.

- **It is an experiment.** The language will change, and your files will have to follow. Pin a commit.
- **It is not proven that agents make fewer mistakes with it.** [We tried](#who-notices), and the difference
  was too small to tell.
- **It has no engine.** It prints scripts, and you run them with what you have: cron, dbt, Dagster, a
  very patient intern. The scripts build every table whole. `sin refresh` loads only what is new, but it is
  made for tests: it writes into a local DuckDB file or ClickHouse folder.
- **It speaks two dialects.** DuckDB and ClickHouse. Postgres, Snowflake, BigQuery and Databricks do
  not work yet. [What a new one needs](CONTRIBUTING.md#a-new-database)
- **It trusts you where it has to.** `sin check --trust` lists what no row could ever refute.
- **It does not know your business.** Call cancelled orders revenue, and it adds them up in perfect
  euros. It asks why the limit is 100, but it cannot tell whether the answer is true.
- **It does not know all of SQL.** What it cannot say goes in as plain SQL, with the columns that it
  promises and a reason: `from sql"""..."""`. There the compiler sees less, and agents do it a lot: 44 of the 48
  programs in our test had such a piece.

## Questions

**Is this a joke?** The mutant is. The compiler is not.

**Don't my tests catch this?** Some of it, once the data are in a database and somebody has written the tests.
How many do you have?

**Why is the command called `sin`?** You will type it all day, and `heresy` is exactly twice as long.

**Why do the files end in `.each`?** A program says what *each* order and *each* barrel is.

**Does it replace dbt?** No. dbt runs your models, Heresy writes what is inside. Every table comes out
as one `select`, so it fits into a model.

**Is my SQL really that bad?** Run [`usual.sql`](examples/slime/usual.sql) again.

**Can I use it in production?** NULL also thought that the barrel was safe.

**Why does the duck have three eyes?** Bad join.

**Why do Snowflake and Databricks leak?** They are innocent, it is the SQL inside. Both names and logos
are trademarks of their owners, who have nothing to do with this lake.

**What does NULL think about all this?** `NULL`.

## Contributing

<img align="right" width="101" src="docs/assets/bucket.png" alt="A mop stands in a bucket full of slime.">

There is a second mop. Did a wrong number get past NULL? That is the best bug report there is.
[Confess](https://github.com/fyrr-ai/heresy/issues/new/choose) with the smallest program that shows
it and the number you expected. New sins are welcome too: one `.each`, one `.sql` and one number that
makes people nervous. [CONTRIBUTING.md](CONTRIBUTING.md) covers the rest.

## License

[Apache License 2.0](LICENSE). See [NOTICE](NOTICE).
