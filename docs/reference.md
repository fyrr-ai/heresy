# Reference

- [Before you run it](#before-you-run-it)
- [Commands and options](#commands-and-options)
- [Exit codes](#exit-codes)
- [How to read the report](#how-to-read-the-report)
- [Later runs](#later-runs)
- [What never happens](#what-never-happens)
- [Changes](#changes)
- [Planted mistakes](#planted-mistakes)
- [Unit tests](#unit-tests)
- [JSON](#json)
- [What is left out](#what-is-left-out)
- [If it is slow](#if-it-is-slow)

## Before you run it

```sh
dbt build                                              # the tables have to be there before the next command
dbt docs generate                                      # target/manifest.json and target/catalog.json
dbt compile --full-refresh --target-path target/full   # for incremental models: the SQL of a full refresh
```

For [ClickHouse](clickhouse.md), run these commands against a development target with dbt-clickhouse.
The manifest selects the adapter. Use `sin sql` to inspect the translation.

With dbt 2 on DuckDB the second command is `dbt compile --write-catalog`, and so it is wherever these pages say `dbt docs generate`. We have tried `sin`
with dbt 1.12 and dbt 2.0. dbt 2 brings a DuckDB of its own, which is an older one (1.5.4). `sin` runs your SQL on the `duckdb` that you give it.
Where the two are not the same, it speaks of the newer one.

The second command compiles an incremental model as a later run, `dbt compile --full-refresh` as the first one. `sin` needs
both. Run them again after every change, in this order, and `sin` right after them: every dbt command writes a new
`manifest.json`, and after `dbt test` of dbt 1 the SQL of the models is not in it. If you have deleted a test, delete
`target/partial_parse.msgpack` as well, or dbt 1.12 may keep it.

An ephemeral model has no table. dbt copies its SQL into the models that read it, so it is checked there.

`sin` starts `duckdb` from your PATH, or what `DUCKDB` points to. It has to be version 2.0 or later.

## Commands and options

| Command | |
| --- | --- |
| `sin check [MODEL...]` | Checks the models that you name, or all models of your project. Those of packages are computed, not checked. `orders.v2` is one version of a model, and `orders` is all of them |
| `sin same MODEL OTHER` | Do two models give the same rows? [What that is good for](two-agents.md) |
| `sin sql [MODEL...]` | Prints the DuckDB SQL for the first and later runs. With `--json`, each entry in `models` has `model`, `columns`, `sql`, `later` and `not_checked`. A later run also lists `strategy` and `key`. This command inspects SQL and exits 0 even when a model has no translation |
| `sin mutate [MODEL...]` | Plants mistakes into the SQL and shows the ones that no test notices |

| Option | |
| --- | --- |
| `--against DIR` | `check`: only what is different from the `target` folder of an earlier version, and what that moves |
| `--only LIST` | With `--against`: the change is meant to move these, `orders` or `orders.tax,customers`, and nothing else. A name that neither version has is an error |
| `--strict` | `check`: what is open (?) or not checked (-) counts as well |
| `--yaml` | `mutate`, `same`: prints the databases as [unit tests of dbt](#unit-tests) |
| `--json` | Prints the result for a program |
| `--samples N` | With `--json`: hands out N databases and runs of each model with all rows, so that you can compute them elsewhere |
| `--target DIR` | Where dbt put its files, `target` as a rule |
| `--states N` | About so many databases for each model, 60000 as a rule, 12000 for `mutate`. The ordinary days and some others are always among them |
| `--seconds N` | Time for each model, about 10 as a rule. Give it more on a slow machine |
| `--steps N` | Steps away from an ordinary day, 6 as a rule |
| `--jobs N` | Models at the same time, 4 as a rule |
| `--version` | Which `sin` this is |

## Exit codes

| | |
| :-: | --- |
| 0 | Nothing is wrong. There may be open questions (?) and things that were not checked (-) |
| 2 | `check`: something is wrong (✗), with `--strict` also if something is open (?) or was not checked (-), and with `--against` also if something can go wrong now that could not before. `same`: the two models differ, even if no database of the sources shows it. A text instead of a number is a difference, and an `INTEGER` instead of a `BIGINT` is only a note (·). `mutate`: there are mistakes that no test notices |
| 1 | `sin` could not run, or could check none of the models, with `--strict` as well |

The last line of the report counts them: `4 models, 240,068 databases, 2.3 s: 1 wrong, 7 open, 0 not checked`. After `sin same` it
ends with `no difference`, `they differ` or `not compared`.

## How to read the report

```text
revenue_by_country  60,007 databases of up to 6 rows a table, all that are within 2 steps of an ordinary day
```

An ordinary day has one row in each table. A step is one thing that happens: a row arrives, changes or goes away. So all databases were
tried that are two such things away from an ordinary day, and a sample of those that are further. If the SQL counts rows, as in
`limit 30`, the line goes on: `and some of up to 32 rows`. [More about it](how-it-works.md#which-databases-it-tries)

A file that your SQL reads is called by the end of its path: `prices.csv`, or `old/prices.csv` if there is another one of that name.

| Line | It means |
| --- | --- |
| `✓ 3 tests hold in all of them` | In every database that was tried. [What that does not say](how-it-works.md#what--does-not-say) |
| `✓ 2 tests watch the data, and hold if raw.customers.customer_id is never NULL …` | They fail only where the data break the rule that is named. They are there to watch it, and that is their job |
| `✓ 2 tests hold in 60,014 databases of the sources, because …` | The SQL of the model alone would let them fail, but the models before it never give what it takes |
| `✓ the order of the rows matters in none of them` | [What that covers](how-it-works.md#what-it-checks) |
| `✓ no sum counts a row twice in any of them` | [What that covers](how-it-works.md#what-it-checks). If the SQL of some columns is too tangled for that, the line names the ones that were checked |
| `? unique_orders_order_id` | A test that can fail, and how |
| `would hold if raw.barrels.order_id is never there twice` | A promise about the data that would be enough. If it is true, write it down as a test. If it is not, the SQL is wrong |
| `? the same rows in another order give the same result` | Luck decides, because DuckDB promises no order there. `sin` shows two results |
| `? revenue never counts a row of raw.orders twice` | It does. A join repeats the row |
| `in other databases, litres counts a row twice as well` | The same mistake in another column. One example is enough |
| `· litres counts a row of raw.barrels once for each row that is joined to it: right for a price, wrong for a total` | Many rows look up the same one. For a price that is mostly what somebody wants |
| `· it is not known what total adds up, …` | The SQL of this column is too tangled, so nobody looked whether it counts a row twice |
| `? every number is finite` | Something is divided by zero |
| `? the run stops if raw.orders.amount is x: …` | DuckDB ends with an error. For a translated query, check the example on ClickHouse as well |
| `· the run stops at a value that the SQL does not take, in raw.orders.amount (such as 1234567.89)` | A text that is no number, or a number that is too large for a `cast`. It should stop there |
| `· total_is_right stops by itself in 12 databases, …` | The SQL of the test ends with an error there, so it says nothing about them |
| ``· line 14: `amount > 100` makes no difference in any of them, …`` | No row of any database gets past this condition, and without it every database gives the same result. Either no row can, as after `when amount > 10`, or `sin` did not find the right ones, and then `✓` says nothing about this line. If the line belongs to a model before this one, it is `line 14 of orders` |
| `… then 30 more rows arrive in raw.sales` | It takes as many rows as the SQL counts, so the question is whether there are ever so many |
| `another order of these rows gives another table` | Luck decides here as well, so you may get another table than the one that is shown |
| `- … not checked, …` | And why |
| `- left out, because no small database passes them: …` | A test like "there are at least 1000 rows". `sin` goes on without it |
| `- not traced to the sources: …` | The models before this one could not be computed from the sources. What breaks for contents that `sin` made up may be impossible, so it is never more than a ? |

## Later runs

For an incremental model the report has one line for everything that can happen between two runs. Four of them have to work in
any case, those with ✗. The others are questions to you:

| In the report | In JSON | Word for `never` | If it breaks |
| --- | --- | --- | :-: |
| nothing happens | `nothing` | | ✗ |
| a day goes by | `day` | | ✗ |
| the first rows arrive | `first` | `first` | ? |
| a row arrives with a newer date | `newer` | | ✗ |
| a version ends and the next one starts (in a snapshot) | `version` | `change` | ✗ |
| a row arrives with the same date as the newest one | `same` | `same` | ? |
| a row arrives late | `late` | `late` | ? |
| a row has no date | `undated` | `undated` | ? |
| a row changes and gets a newer date | `changed` | `change` | ? |
| a row changes and gets no newer date | `silent` | `silent` or `change` | ? with a `unique_key`, · without |
| a version ends and no other one starts | `ended` | `delete` | ? |
| a row arrives in a joined table after the rows that need it | `behind` | `behind` | ? |
| a row changes in a joined table | `beside` | `change` | ? |
| a row is deleted | `gone` | `delete` | · |

The ✗ is a ? if a promise that nobody made would save the table, if it takes many rows, or if `sin` could not trace it to the sources.

`the first rows arrive` stands for a table that is still empty when they come: there were no rows at the first run, or the model has left all of
them out. If the SQL falls back to a date for this, as in `coalesce(max(paid_at), '2000-01-01')`, the line names it: `the first rows arrive (paid_at after
2000-01-01 00:00:00)`. Only later rows are tried, and one from that very moment or before would be lost.

The line above them says how many runs were tried, and what is taken for granted:

- `but for loaded_at, the time of the run`: this column only says when the run was, so it differs from a full refresh in any case, and
  nobody compares it.
- `as long as orders is too`: the model reads another incremental model. Its table is taken to be right, because it has a report of its own.

"Date" is the column by which your later SQL picks the new rows, whatever it is called. `sin` finds it in the comparison with
`{{ this }}`, with the clock, or with the newest row of the source. "Newer" is newer by a minute as well: a model that goes by
`sold_at::date` loses what comes later on the same day, and that is `✗`. For late rows it also says how late they may be, if there is a limit:
`a row arrives late by more than 3 days`. What does nothing to the model is not told: a `✓` needs a run with rows in the table.

Two things at once are told if neither does harm alone. A later run that takes the newest day of the source survives every new row, but not
`a row arrives with a newer sold_at, and another one`: if two days have come since the last run, one is lost. If that depends on how far
apart the two are, the line says so, and it is a question: `…, and another one, more than 1 day apart`. And if it takes more than two, there is
a line about many: `many rows arrive with a newer sold_at`. Three things of different kinds at once are not tried.

For ClickHouse, see [incremental strategies](clickhouse.md#later-runs). On DuckDB it runs the statements that dbt-duckdb sends for `append`, `delete+insert` and `merge`, with one key or several. Those of dbt 2.0 do the same, but a
`merge` stops there if a later run gives a column that the table does not have. The later runs are not checked for

- microbatch and strategies of your own,
- `incremental_predicates`, `merge_clauses`, `merge_update_columns` and their relatives,
- a later run with other columns than the first, unless `on_schema_change` is `ignore`, which is what dbt does if you say nothing,
- SQL that asks for the newest date while it is compiled (`run_query`), because that date is a constant by then.

A model with `full_refresh: false` is not checked at all, because nobody can say what it should contain.

## What never happens

Tests say what is in a table. What happens to it, only you know. Write it next to the source, the seed or the model:

```yaml
sources:
  - name: raw
    tables:
      - name: sales
        config:
          meta:
            heresy:
              never: [change, delete]
              late: 3 days
```

| Key | |
| --- | --- |
| `never` | A list of these words: `first`, `same`, `late`, `undated`, `behind`, `change`, `silent`, `delete` |
| `late` | Rows come at most this late: `30 minutes`, `6 hours`, `3 days`, `2 weeks` |
| `fixed` | For a seed: `true` if its rows are always those of its file, `false` if they stand for something that arrives. Without it, seeds are fixed if any model of the project reads a source |

A word that `sin` does not know is an error. It would be a pity if `nevre` were taken for a promise.

`first` says that there are rows when the model runs for the first time. If the model leaves some of them out, that is not enough: a first day
with nothing but cancelled orders gives an empty table as well, and `sin` still asks about it.

## Changes

```sh
git worktree add ../main main
(cd ../main && dbt build && dbt docs generate && dbt compile --full-refresh --target-path target/full)
sin check --against ../main/target
```

`sin` compares the SQL of both versions and checks every model that has changed, and every one behind it. Another `unique_key` is a change as
well, and so are other rows in a seed that is [`fixed`](#what-never-happens). Layout and comments are none. For each of these models it says

- `≠ other values in revenue than before`, with a few rows that show it, or `· the same rows as before in 60,014 databases`,
- `? line 12: … that made no difference in any of them`: this piece of the change does nothing, at least nothing that `sin` could find,
- `· the same rows as before in 60,014 databases; in 12 of them the order of the rows decides, and they agree for some of the orders`: both
  versions depend on luck there, and nobody can say more,
- what was broken before as well, for the same reasons. That is a note (·) now, `as before the change`. So you can use `sin` in CI from the first
  day, without repairing everything first. If something can go wrong that could not before, `sin` ends with 2, even if it is only a question,
- whether it breaks the test of a model that has not changed, as a customer who is gone breaks a `relationships` test on the orders,
- `· unique_orders_id fails now where it did not before, and then dbt stops before it gets here`, on a model behind the one with this test.

The lines beside the models are about everything else that has changed:

| | |
| :-: | --- |
| ? | A test or a unit test is gone. A test only warns now, or asks for something else |
| ? | A setting of a model that `sin` does not run is another one, such as the strategy of a snapshot |
| ✗ | With `--only`: a model is gone that you have not named |
| · | A test is gone that only warned, a unit test asks for something else, or a model is gone |
| - | The SQL of a snapshot, a Python model or a strategy of your own is another one. The line names the models behind it |
| - | A model reads a file with other options than before. To `sin` these are two files, so a difference that it shows may not exist. The same for the two models of `sin same` |
| - | A seed has other rows than before, and those of before are not there, because the older `target` folder is not beside its CSV files. Keep the whole project of the version before, as below |

With `--only` you say what the change is meant to move. Everything else that moves is `✗`. It is a `?` if it takes contents that
no database of the sources led to: `none of 60,014 databases of the sources led to such contents`. `--only` is about what a full refresh
gives. What the change does to later runs stands in their lines, with `which was not so before the change`.

Where the order of the rows decides, as in `limit 10` with a tie, a difference may be nothing but luck. Then `sin` tries other orders: all of them
if there are no more than 720, and some otherwise. It tells the difference only if none of them gives both versions the same result.

In GitHub Actions:

```yaml
- run: dbt build && dbt docs generate && dbt compile --full-refresh --target-path target/full
- run: |
    git worktree add ../main origin/main && cd ../main
    dbt build && dbt docs generate && dbt compile --full-refresh --target-path target/full
- run: sin check --against ../main/target
```

## Planted mistakes

`sin mutate` plants up to 80 mistakes into a model, one at a time, and runs the model again on 12,000 databases. It asks the tests with
severity `error` that read this model, but none that reads what is made from it, and the unit tests of dbt that pass today.

| | |
| --- | --- |
| your tests notice it | Wherever the result changes, a test fails, or a unit test does |
| most of the time | In at least half of the databases in which the result changes |
| nobody notices it | In fewer. With an example that shows it |
| it does not change the result | In no database |

## Unit tests

`sin mutate --yaml` and `sin same --yaml` print a database as a [unit test of dbt](https://docs.getdbt.com/docs/build/unit-tests). Copy it into a YAML file next
to the model. The rows that it expects are what the model gives today, so read them first. Sometimes there is a comment as well, or instead:

| Comment | |
| --- | --- |
| `# priced reads prices.csv, and a unit test of dbt cannot say what is in a file` | No test. The same for a model that reads an ephemeral one, and for one that asks what time it is |
| `# another order of these rows gives another result, …` | The model depends on luck, and `sin` found no rows with which it does not. So the test can fail although nobody has changed anything |

## JSON

`sin check --json` and `sin same --json` print one object:

| Key | |
| --- | --- |
| `wrong`, `open`, `seconds` | How many ✗, how many ?, and how long it took |
| `models` | One object for each model, see below |
| `not_checked` | A list of `{model, what, why}`: everything that nobody looked at. `what` is `null` for a whole model, otherwise a test or `later runs` |
| `beside` | A list of `{what, level}`: what is said beside the models, for example about a test that is gone. `level` is `note`, `open`, `wrong` or `not checked` |

And a model:

| Key | |
| --- | --- |
| `model`, `databases` | |
| `complete_within_steps` | All databases within so many steps of an ordinary day are among them |
| `claims` | A list of `{about, answer, level, before_the_change, promises, also, example}` |
| `runs` | Of an incremental model: `{tables, a_day_apart, not_compared, taken_to_be_right, tried, stops, events}` or `{not_checked}`. Not compared are columns with the time of the run, and taken to be right are other incremental models |
| `moved` | With `--against` and for `same`: `{databases, columns, rows, together, unexpected, traced, order_decides, stopped_by, no_difference}`. The columns and the rows that moved, what moved against `--only`, whether databases of the sources show it, in how many of them the order of the rows decides, the tests that newly stop dbt before it gets here, and the pieces of the change that do nothing |
| `without_effect` | A list of `{line, now, model}`: the conditions that make no difference in any of the databases, and the model that they stand in |
| `stops`, `strict`, `tests_that_stop` | What makes DuckDB stop: values, texts that do not fit, and tests that end with an error |
| `not_checked`, `left_out`, `not_traced` | What the lines with `-` say |
| `samples` | With `--samples`: `{day, databases, runs, left_out}`. `day` is what the clock says, each of the `runs` has the two `days` on which dbt ran, and `left_out` names the tests of other models that these databases do not pass |

And in these:

| Key | |
| --- | --- |
| `answer` | `holds`, `watches` (it watches the data), `needs` (it would hold if the `promises` were kept), `broken`, `unreached` (it breaks only for contents that the models before it never gave) or `unclear` |
| `level` | `note` (·), `open` (?) or `wrong` (✗), and `survives` (✓) for an event |
| `also` | The other sums that count a row twice in some database |
| `example` | `{steps, tables, result, other}`: what happened, the rows of the tables, and what the model gives. `other` is what the other version gives, or what the model gives for the same rows in the opposite order, if that is something else. For an event `{tables, after, days, events, stops, result, other, full_refresh}`: the rows before it and after it, the days of the two runs if they are not the same, what happened, and both tables |
| `tables` of `runs` | `{table, new_rows_by, compared_with, first_rows_after, new_rows_by_before_the_change}`: the column by which a later run finds the new rows, whether it compares it with its own `table` or with the `clock`, and what the SQL falls back to while the table is empty |
| `events` | `{event, table, and, and_in, event_before_the_change, many_rows, tried, wrong, level, before_the_change, promises, harmless_up_to_seconds, before_the_change_up_to_seconds, example}`. `and` is the second one, if two things happened, and `many_rows` says that it takes more than two. `harmless_up_to_seconds` is how late a row may be, or how far apart two new ones. If the change made it go by another column, the same row can be another event for the version before |

`sin mutate --json` prints `{models, not_checked}`. A model has `noticed`, `mostly_noticed`, `silent`, `no_difference`, `never_led_to`, `examples`,
`not_asked` and `not_traced`, and a mistake is `{line, now, mistake}`.

## What is left out

Each time with a line that says so:

- Python models
- Models with a hook that changes their rows, or a setting before they run, as `set timezone` does
- SQL that gives another result each time: `random()`, `uuid()`, a sample and the like
- SQL whose result has other columns if the data are others: `pivot` without an `in` that names them
- SQL that reads a table which dbt does not know. Make it a source
- Models whose tables were not there when `dbt docs generate` ran, because then nobody knows their columns
- Models with more than 60 others between them and the sources, or that read more than 255 tables
- Models for which `sin` found no data that pass all tests and give a row
- [Some kinds of later runs](#later-runs)
- Tests of an ephemeral model, because it has no table, and tests that read nothing that dbt knows

All other tests are checked, also your own SQL and those from packages. `unique`, `not_null`, `accepted_values`, `relationships` and
`unique_combination_of_columns` are understood as well, so that `sin` can use them as promises.

## If it is slow

A model gets about ten seconds, plus as much again if something has to be traced to the sources or compared with an earlier version. Name the
model that you are working on, or use `--against`. `--states 4000` finds every mistake in [our own collection](../tests/attic). Each of
the `--jobs` runs a DuckDB of its own with one thread and up to 2 GB of memory. A model with hundreds of columns gets fewer databases, so that they
fit.

On a slow machine fewer databases fit into the ten seconds. If your CI sees less than you do, give it more time: `--seconds 60`. On Linux, only the
time counts in which `sin` and DuckDB work, and not the time in which they wait for other programs. So on a busy machine it takes longer there, but it
checks about as much.
