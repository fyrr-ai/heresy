<p align="center">
  <img src="docs/assets/banner.png" alt="HERESY in dripping green letters over a lake of glowing slime at night. In front of the moon stands NULL, a green mutant janitor in purple overalls with a slimy mop. Two barrels leak into the lake, and a rubber duck with three eyes swims past.">
</p>

<p align="center">
  <a href="#two-models-that-everybody-writes">What it finds</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#the-seven-deadly-sins-of-incremental-models">Seven sins</a> ·
  <a href="#change-it-without-fear">Changes</a> ·
  <a href="#let-two-agents-sin">Two agents</a> ·
  <a href="#can-you-trust-it">Evidence</a> ·
  <a href="#what-it-cannot-do">Limits</a> ·
  <a href="#questions">Questions</a>
</p>

**Your dbt tests are green. Your numbers can still be wrong.**

Heresy runs your models on tens of thousands of tiny databases, and shows you one of the smallest that break them:

> An order of 1.00 at 10:00, then `dbt run`. An order of 2.50 at 23:30, then `dbt run`.<br>
> Your table says 2.50. A full refresh says 3.50.

There is nothing to write. It reads the SQL that dbt compiled and the tests that you already have. It connects to nothing, neither to a
warehouse nor to us. It checks dbt projects on DuckDB and, experimentally, [ClickHouse](docs/clickhouse.md).

## Two models that everybody writes

Slime Inc. sells slime by the barrel. This is its revenue by day. All three tests of the model pass.

<!-- file: examples/slime/models/revenue_by_day.sql -->
```sql
{{ config(materialized='incremental', unique_key='day') }}
select ordered_at::date as day, sum(amount) as revenue, max(ordered_at) as last_order
from {{ ref('orders') }}
where status <> 'cancelled'
{% if is_incremental() %}
  and ordered_at > (select max(last_order) from {{ this }})
{% endif %}
group by day
```

<!-- sin: examples/slime check revenue_by_day -->
```text
  107,410 times something happens between two runs. Is the table then what a full refresh gives?
    ✓ nothing happens
    ? the first rows arrive: rows are missing
    ✗ a row arrives with a newer ordered_at: rows are out of date
        raw.orders      order_id 1  amount 1.00  status paid  ordered_at 2026-03-01 10:00:00  updated_at 2026-03-01 10:00:00
      dbt run, then another row arrives in raw.orders: order_id 2, amount 2.50, status shipped, ordered_at 2026-03-01 23:30:00, updated_at 2026-03-01 23:30:00, dbt run
      → revenue_by_day  day 2026-03-01  revenue 2.50  last_order 2026-03-01 23:30:00
      → full refresh    day 2026-03-01  revenue 3.50  last_order 2026-03-01 23:30:00
```

One order in the morning, one in the evening, and the second run throws the morning away. No test says so,
because nobody writes a test for the second run. The question above it is a second mistake: if the table is
empty on the first day, it stays empty.

And this is its revenue by country. Its tests pass as well.

<!-- file: examples/slime/models/revenue_by_country.sql -->
```sql
select c.country, sum(o.amount) as revenue, sum(b.litres) as litres
from {{ ref('orders') }} o
join {{ source('raw', 'barrels') }} b on b.order_id = o.order_id
join {{ source('raw', 'customers') }} c on c.customer_id = o.customer_id
where o.status <> 'cancelled'
group by c.country
```

<!-- sin: examples/slime check revenue_by_country -->
```text
  ? revenue never counts a row of raw.orders twice
      an ordinary day, then the same row arrives in raw.barrels once more
        raw.orders          order_id 1  customer_id 1  amount 1.00  status paid  updated_at 2026-03-01 10:00:00
        raw.barrels         order_id 1  litres 1
                            order_id 1  litres 1
        raw.customers       customer_id 1  country a
      → revenue_by_country  country a  revenue 2.00  litres 2
      would hold if raw.barrels.order_id is never there twice
```

An ordinary day has one row in each table, and one step later there are two barrels. The order is paid twice.
The last line is what somebody would have to promise. Nobody can, because people do buy two barrels. So the SQL
is wrong.

## How it works

<table>
  <tr>
    <td align="center" width="33%"><img width="170" src="docs/assets/agent.png" alt="A purple octopus with a wild look writes with three pencils at once and holds up a sheet."></td>
    <td align="center" width="33%"><img width="157" src="docs/assets/duck.png" alt="A rubber duck with three eyes swims in slime and holds a sheet in its beak. It says SQL."></td>
    <td align="center" width="33%"><img width="170" src="docs/assets/null-nope.png" alt="A green mutant with a mop gives a paper back. It is stamped NOPE."></td>
  </tr>
  <tr>
    <td valign="top"><b>1. You or your agent write dbt models.</b> As always. <code>dbt build</code> checks them on the rows of today.</td>
    <td valign="top"><b>2. The duck runs them on the rows of tomorrow.</b> It starts with one row in each table. Then a row arrives, changes or goes away, step by step, as your tests allow. DuckDB runs your SQL on 60,000 of these databases at once, in a few seconds.</td>
    <td valign="top"><b>3. You see what breaks.</b> A test that fails, a number that depends on the order of the rows, an amount that counts twice, a table that a later run spoils. Each with as few rows as the duck could find.</td>
  </tr>
</table>

That is formal verification for SQL, of the bounded kind. Heresy is a model checker in the spirit of TLA+: it picks values
from your SQL and visits every state that a few steps lead to with them, and a sample of those that are further, instead of a few that somebody
thought of. TLC does that with a specification in TLA+. Here the specification is your tests, so it is TLA+ for dbt, without the TLA+. `sin` prints the bound with every model:
`all that are within 2 steps of an ordinary day`. [What the states, the steps and the values are](docs/how-it-works.md)

| | It means |
| :-: | --- |
| ✓ | It holds in every database that was tried. |
| ✗ | It breaks, and `sin` knows nothing that you could promise to prevent it. The SQL is wrong, or the test is. |
| ? | It breaks if something happens that no test rules out. If it can happen, the SQL is wrong. If it cannot, write that down as a test, and dbt watches it from now on. |
| ≠ | Two versions give different rows. |
| · | Good to know. |
| - | Not checked, and why. |

## Quick start

You need [Rust](https://rustup.rs) 1.88 or later, [DuckDB](https://duckdb.org) 2.0 or later, and a dbt
project that builds on DuckDB (dbt 1.12 or dbt 2) or ClickHouse (dbt 1.12 with dbt-clickhouse).

```sh
cargo install --git https://github.com/fyrr-ai/heresy     # installs one command: sin
cd your-dbt-project
dbt build && dbt docs generate                            # with dbt 2: dbt build && dbt compile --write-catalog
dbt compile --full-refresh --target-path target/full      # only if you have incremental models
sin check                                                 # or only one model: sin check revenue_by_day
```

For ClickHouse, use your usual development target for the dbt commands. `sin` detects the adapter in the manifest
and translates the compiled queries locally. Run `sin sql revenue_by_day` to see the translation.
[Supported features and limits](docs/clickhouse.md)

No project at hand? Clone this repository and start in [`examples/slime`](examples/slime).

`sin` reads the folder `target`, the CSV files of your seeds, and the columns of files that your SQL names. It opens no network
connection, and it has no server.

It ends with 2 if something is wrong (✗). A question (?) does not fail the run, unless you say `--strict`. In CI compare
with your main branch, as [below](#change-it-without-fear): then only what the change has broken counts.
[All commands and options](docs/reference.md)

## The seven deadly sins of incremental models

A later run should leave the table that a full refresh gives. `sin` tries what can happen between two runs: one
thing at a time, and two at a time where each of them alone does no harm. You do not have to ask.

| Sin | What it does | When it goes wrong | |
| --- | --- | --- | :-: |
| <img width="78" src="docs/assets/sins/gluttony.png" alt="An orange blob with a whole barrel in its mouth."><br>[**Gluttony**](examples/sins/models/gluttony.sql) | Eats all rows again at every run | Nothing happens. Rows are there more than once | ✗ |
| <img width="78" src="docs/assets/sins/greed.png" alt="A yellow blob holds up two barrels and grins."><br>[**Greed**](examples/sins/models/greed.sql) | Takes a whole day and gives back an hour | A row arrives with a newer date. Rows are out of date | ✗ |
| <img width="78" src="docs/assets/sins/wrath.png" alt="A red blob with horns, fists and clenched teeth."><br>[**Wrath**](examples/sins/models/wrath.sql) | Never forgives an empty first day: the `max()` of no rows is NULL | The first rows arrive. Rows are missing, for ever | ? |
| <img width="78" src="docs/assets/sins/lust.png" alt="A pink blob with hearts in its eyes."><br>[**Lust**](examples/sins/models/lust.sql) | Has eyes only for the newest: `>` | A row arrives with the same date as the newest one. Rows are missing | ? |
| <img width="78" src="docs/assets/sins/sloth.png" alt="A blue puddle that has almost fallen asleep."><br>[**Sloth**](examples/sins/models/sloth.sql) | Does not look back for those who come late | A row arrives late. Rows are missing | ? |
| <img width="78" src="docs/assets/sins/pride.png" alt="A purple blob with a crown, its eyes closed."><br>[**Pride**](examples/sins/models/pride.sql) | Was right the first time and never looks again | A row changes and gets no newer date. Rows are out of date | ? |
| <img width="78" src="docs/assets/sins/envy.png" alt="A green blob whose eyes stand on stalks and look at somebody else."><br>[**Envy**](examples/sins/models/envy.sql) | Takes what is in the table of a neighbour, at that moment | A row arrives in the joined table after the rows that need it. Rows are out of date | ? |

The first two go wrong on any ordinary day. The others are questions, because whether a row can come late is
something that only you know. They are everywhere: of the 27 incremental examples in the documentation of dbt, [14 lose late rows and
11 stay empty for ever](evidence/patterns.md) if the source was empty at the first run.

Say once, next to the source, what cannot happen, and `sin` stops asking:

```yaml
sources:
  - name: raw
    tables:
      - name: sales
        config:
          meta:
            heresy: {never: [change, delete], late: 3 days}
```

## Change it without fear

<img align="right" width="170" src="docs/assets/null-proof.png" alt="NULL wears round glasses and raises one finger.">

Your agent changed one line. See what else it moved.

You ask for the tax in `orders`. The agent adds it, and tidies up the line below as well:

```diff
-select order_id, customer_id, amount, status, ordered_at
+select order_id, customer_id, amount, amount * 0.21 as tax, status, ordered_at
 from {{ source('raw', 'orders') }}
-qualify row_number() over (partition by order_id order by updated_at desc) = 1
+qualify row_number() over (partition by order_id order by updated_at) = 1
```

Give `sin` the `target` folder of the version before, and say what the change is meant to move:

```sh
sin check --against ../main/target --only orders.tax
```

<!-- test: tax -->
```text
  ✗ other values in customer_id, amount, status, ordered_at than before, and nobody said so
      an ordinary day, then another row arrives in raw.orders: customer_id 2, amount 2.50, status paid, ordered_at 2026-03-01 23:30:00, updated_at 2026-03-01 23:30:00
        raw.orders     order_id 1  customer_id 1  amount 1.00  status cancelled  ordered_at 2026-03-01 10:00:00  updated_at 2026-03-01 10:00:00
                       order_id 1  customer_id 2  amount 2.50  status paid  ordered_at 2026-03-01 23:30:00  updated_at 2026-03-01 23:30:00
      → orders         order_id 1  customer_id 1  amount 1.00  tax 0.2100  status cancelled  ordered_at 2026-03-01 10:00:00
      → orders before  order_id 1  customer_id 2  amount 2.50  status paid  ordered_at 2026-03-01 23:30:00
```

It also follows the change into every model behind it, and says of each one what moves and what does not.
A change that moves nothing but `orders.tax` ends with 0.

## Let two agents sin

<img align="right" width="240" src="docs/assets/authors.png" alt="A purple and an orange octopus each hold up a page of their own. A wall stands between them.">

No tool knows what you meant. If you say revenue and mean it without returns, every test can pass. So give
the request to two agents from different makers. Neither sees the work of the other one. Then compare:

<!-- sin: examples/slime same revenue_by_country revenue_by_country_2 -->
```text
  ≠ other values in revenue than revenue_by_country_2
      an ordinary day, then the same row arrives in raw.barrels once more
        raw.orders            order_id 1  customer_id 1  amount 1.00  status paid  updated_at 2026-03-01 10:00:00
        raw.barrels           order_id 1  litres 1
                              order_id 1  litres 1
        raw.customers         customer_id 1  country a
      → revenue_by_country    country a  revenue 2.00  litres 2
      → revenue_by_country_2  country a  revenue 1.00  litres 2
```

You need no SQL to say which one is right. With `--yaml` the same rows come out as a unit test of dbt, with both
answers. Take away the `#` in front of the right one, and it is a test for ever.
[How to do it, and what it brings](docs/two-agents.md)

## Would your tests notice?

`sin mutate` plants mistakes into a model, one at a time: `max` instead of `sum`, `<` instead of `<=`, a
condition that is gone. It shows those that change the result and, in most of the databases, break no test.

<!-- sin: examples/slime mutate revenue_by_day -->
```text
  ? nobody notices 6
    6 of them would show here
        orders          order_id 1  customer_id 1  amount 1.00  status paid  ordered_at 2026-03-01 10:00:00
                        order_id 2  customer_id 1  amount 2.50  status cancelled  ordered_at 2026-03-01 10:00:00
                        order_id 3  customer_id 1  amount 2.50  status paid  ordered_at 2026-03-01 23:30:00
      → revenue_by_day  day 2026-03-01  revenue 3.50  last_order 2026-03-01 23:30:00
        line 2: `max(amount)` instead of `sum(amount)`
        line 2: `avg(amount)` instead of `sum(amount)`
        line 2: `min(ordered_at)` instead of `max(ordered_at)`
        line 4: `true` instead of `status <> 'cancelled'`
        line 4: `status = 'cancelled'` instead of `status <> 'cancelled'`
        line 4: `status <> 'cancelledx'` instead of `status <> 'cancelled'`
```

Three rows show all six. `sin mutate --yaml` prints them as a unit test of dbt. Read whether the
numbers in it are right, that is the only part that no machine can do.

## Tell your agent

<img align="right" width="134" src="docs/assets/null.png" alt="NULL, a lumpy green mutant with one big and one small eye, gives a thumbs up.">

```text
You    Why has our revenue doubled?
Agent  You're absolutely right! I joined the payments twice. Fixed!
You    Now it is zero.
Agent  You're absolutely right!
```

Paste this into its instructions:

```text
After every change to a dbt model run `dbt build`, `dbt docs generate` (with dbt 2
`dbt compile --write-catalog`), `dbt compile --full-refresh --target-path target/full` and
`sin check --against <target folder of main> --only <what you were asked to change>`.
Repair the SQL of everything marked ✗. For everything marked ? decide whether it can
happen. If it can, repair the SQL. If it cannot, add the test that rules it out. If you
do not know, ask me, and show me the rows that `sin` printed. Never weaken a test.
```

## Can you trust it?

A checker that is wrong is worse than none. So we did our best to prove that `sin` is wrong, by [rules](evidence/RULES.md) that we wrote down before:

| | |
| --- | --- |
| **dbt has to agree** | The real dbt builds 2,366 databases of `sin`, runs the tests, and runs once more after something has happened. Every table is the one that `sin` predicted. |
| **TLC has to agree** | We described ten ways to load a table in TLA+, by hand. We asked TLC and `sin` 76 questions about what they survive, and got the same answers. |
| **A slow and simple program has to agree** | It shares no code with `sin` and tries one small database after the other. In 600 pairs of queries, written by lot, it found nothing that `sin` had missed. |
| **Old mistakes have to show** | 26 bug fixes of public projects, before and after. `sin` found 14 at the first try. Now it finds all of them, but now it has seen them. |
| **Strange projects have to make sense** | 80 public dbt projects, and 40 of them only once, at the end. There `sin` shows 15 ✗ in 392 models. Two readers say that 10 of them can happen and 2 cannot, and disagree about 3. |
| **A change has to show** | We changed one thing in one model, and 61 times that moved a table. `sin` shows 58 of these changes and could not check 3. The tests of the projects noticed 6: they fail only if a promise is broken. |
| **Strangers tried to break it** | Three AI models of three makers, with one order: prove that it is wrong. In the third round 68 of 202 answers were. In the sixth, with two of the three, it was 28 of 211. After each round we repaired it. |

[How we did it, all numbers, and what they do not show](evidence/README.md)

If no row of any database gets past a `when`, an `if` or a `filter` in your SQL, the report names the line. So you also know where nobody has looked.

## What it cannot do

<img align="right" width="118" src="docs/assets/floor.png" alt="A yellow sign stands in a puddle of slime. It says WET FLOOR.">

NULL has not mopped here yet.

- **It is bounded.** `✓` means: in all of these databases. It is no proof for tables of any size. Most mistakes show in a
  small example, and TLC and Alloy live from the same bargain. [What ✓ does not say](docs/how-it-works.md#what--does-not-say)
- **It does not know what you meant.** It finds SQL that contradicts your tests, its own full refresh, or itself.
  A number that is wrong on every day and in every run looks right. For that you need
  [a second author](#let-two-agents-sin).
- **It runs DuckDB.** For ClickHouse it checks a translation. Confirm a finding on ClickHouse before changing a model.
  Projects for Snowflake, Databricks or BigQuery still have to build on DuckDB first.
- **It leaves some models out, and says so:** Python models, SQL that gives another result each time, and the later runs of
  microbatch models and of incremental strategies of your own. [The list](docs/reference.md#what-is-left-out)
- **It has only been tried on Linux.** It should run on macOS as well. On Windows, use WSL.
- **It is young.** Tell us [what it got wrong](https://github.com/fyrr-ai/heresy/issues/new?template=confession.yml).

## Questions

**Is this a joke?** The mutant is. The model checker is not.

**Is "model checker" a pun?** It is a checker for models, and it is a model checker. We could not believe our luck either.

**Is that really formal verification?** Of the bounded kind. `sin` proves nothing about tables of any size. It goes through every state within a
number of steps, as TLC and Alloy do, and prints that number. What a step is, and which values it tries, it takes from your SQL and your tests,
[by rules that we wrote](docs/how-it-works.md#which-databases-it-tries).

**Is that not what dbt tests are for?** dbt tests look at the rows that you have. `sin` looks at the rows that you
could have, and at the second run.

**Does it need my data?** No. It makes its own.

**How is it different from …?** Others prove that two queries are equal, find the grain of a query, or plant mistakes into
dbt models. We know of nobody who goes through what can happen between two runs of an incremental model, and makes up the
data for it. [Who else does this](docs/prior-art.md)

**What happened to the language?** Heresy was a language that compiled to SQL. It caught 18 of our 20 mistakes, but when AI
models wrote reports in it, they were wrong nearly as often as in dbt. So we kept what worked, the
checks, and threw away what did not. The language is in the history of this repository.

**Why is the command called `sin`?** You will type it all day, and `heresy` is exactly twice as long.

**Why does the duck have three eyes?** Bad join.
