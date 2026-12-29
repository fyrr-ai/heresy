# Is it true?

A checker that is wrong is worse than none. So we did our best to prove that `sin` is wrong. What counts was written down
[before we measured](RULES.md), and what we changed after we had seen a result stands at the end of that page.

| We asked | Answer |
| --- | --- |
| [Does dbt build what `sin` shows?](#does-dbt-build-what-sin-shows) | Yes. 2,366 databases and 995 later runs, and every table is the one that `sin` predicted |
| [Does TLC say the same?](#does-tlc-say-the-same) | Yes. The same answers to 76 questions about ten ways to load a table |
| [Does a slow and simple program find more?](#does-a-slow-and-simple-program-find-more) | No. 600 pairs of queries, and none in which it finds a difference that `sin` does not |
| [Does it invent differences?](#does-it-invent-differences) | No. 20 in 397 pairs that a public collection calls equal, and all 20 are true |
| [Does it find known mistakes?](#does-it-find-known-mistakes) | 14 of 26 at the first try. All of them, after we had repaired it |
| [What does it say about projects that it has never seen?](#projects-that-it-has-never-seen) | 15 ✗ in 392 models. Two readers say that 10 of them can happen and 2 cannot, and disagree about 3 |
| [Does it see what a change moves?](#does-it-see-what-a-change-moves) | It shows 58 of 61 edits that moved a table, and could not check the other 3. Three tables that it shows cannot move |
| [Can somebody break it who wants to?](#can-somebody-break-it-who-wants-to) | Yes |
| [How fast is it?](#how-fast-is-it) | Two seconds for each model, and five on a busy machine |

Measured on 28 and 29 December 2026 with DuckDB 2.0.1, dbt 1.12.8 and dbt-duckdb 1.12.0, on a laptop with an Intel i9-12900H that had other work at the same time.
The projects that `sin` had never seen were asked once, with the binary of that hour (SHA-256 `04082bf5…`), and so were the changes in them. What we learned there was repaired
afterwards. The changes in the first half, the first try of the 26 bug fixes and the rounds with the reviewers were made with the binaries before that one. All other numbers are from
the last one (`04949afc…`). Since then only the text of a few messages has changed, and one message is new: that a file is read with other options than before.

## Does dbt build what `sin` shows?

`sin` computes all databases of a model with one query, and it sends the statements of a later run without dbt. So it could be wrong in
a way that nobody sees in the report. [`replay.py`](../tests/replay.py) takes every example that stands in a report, and more databases and later runs by lot.
It fills real tables with them, lets dbt build the models and run the tests, lets the event happen, and lets dbt run once more.
Then it compares every row and every failed test with what `sin` said.

| Project | Databases | Tests | that fail | Later runs | that leave a wrong table | dbt disagrees |
| --- | --: | --: | --: | --: | --: | --: |
| [`tests/attic`](../tests/attic), odd models that others have thought of | 421 | 2,560 | 77 | 252 | 184 | 0 |
| [`tests/strangers`](../tests/strangers), models of the reviewers | 431 | 3,652 | 67 | 222 | 172 | 0 |
| [`tests/rentals`](../tests/rentals), more of them | 311 | 2,127 | 87 | 21 | 18 | 0 |
| [`tests/kiosk`](../tests/kiosk), ten ways to load a table | 40 | 288 | 0 | 82 | 60 | 0 |
| [`examples/slime`](../examples/slime) and [`examples/sins`](../examples/sins) | 49 | 446 | 0 | 68 | 49 | 0 |
| [`patterns`](patterns), the examples of the dbt documentation | 108 | 504 | 0 | 184 | 117 | 0 |
| 40 public projects of the learning half | 508 | 2,513 | 209 | 64 | 55 | 0 |
| 40 public projects that it had never seen | 498 | 3,096 | 152 | 102 | 84 | 0 |
| Together | 2,366 | 15,186 | 592 | 995 | 739 | 0 |

410 of the databases and 654 of the later runs are examples from the reports. Among the later runs are some that leave a wrong table, and among the tests
are some that fail: dbt gets the same wrong table, and the same test fails.

Two things it cannot judge. If the order of the rows decides what a model gives, there is nothing to compare. So 197 examples are left out, and the report says of
each of them that another order gives another table. And `now()` in a model becomes the time that `sin` has used, so a mistake of `sin` about the clock itself would not show.
A few macros make a calendar that ends today. For those it takes the SQL that dbt had compiled before, because another day gives another table.

**dbt 2.0.20** does the same with five of our own projects, 981 databases and 664 later runs, and four odd models of `tests/attic` get another table there.
It brings a DuckDB of its own, version 1.5.4. That one stops at the logarithm of 0, where DuckDB 2.0 gives `-inf`. And of two conditions in a `where` it looks at another one first,
so it never comes to an `error()` at which DuckDB 2.0 stops. One model gives a new column in a later run, and there a merge of dbt 2 stops.
And where a later run of the last one stops, which is as predicted, the rows are gone that dbt 2 had deleted before.

```sh
python tests/replay.py tests/kiosk 4
```

## Does TLC say the same?

[`Kiosk.tla`](tla/Kiosk.tla) describes ten ways to load a table: add the rows that are newer, merge by a key, throw away the last days and
load them again. It was written by hand, from what they mean. Their SQL is in [`tests/kiosk`](../tests/kiosk). Then we asked both what each of them survives:
a late row, a row of the same second, a changed row, a deleted one. TLC visits 128,327 states. Ten ways and ten events make 100 questions, and 24 of
them cannot be asked: nine of the models join nothing, so nothing can happen in a joined table, and where the table goes wrong although nothing happens,
nobody asks for more. To the other 76 both give the same answer.

Two things are not quite the same in both. In the specification a day has two hours and `lookback` goes back one day, and in the SQL it goes back three.
And of the model that reads everything again `sin` does not say which rows are late, so there its answer for a new row counts for three events.

That says that `sin` and a description by hand agree about these ten ways. It asks about one event at a time, and it does not say that `sin` reads
everybody's SQL rightly. For that there are the replays above.

TLC also checks what `sin` takes for granted: that one run is enough. In the model any number of runs may follow each other, with any number of
harmless events between them, and the table is right after each.

```sh
python evidence/tla/kiosk.py tla2tools.jar      # needs Java
```

## Does a slow and simple program find more?

[`small.py`](small.py) writes a query by lot and changes one thing in it. Do the two still give the same rows? It fills the tables with every
database of at most two rows a table, or 2,000 by lot if there are more, and runs both queries on one after the other. It shares no code with `sin`.

| Of 600 pairs | |
| --: | --- |
| 312 | both find a difference |
| 232 | both find none |
| 40 | only `sin` finds one, and it is true |
| **0** | **only the slow one finds one** |
| 7 | `sin` does not check the pair |
| 9 | DuckDB does not run one of them |

An amount is NULL, 1, 7, a number of the queries or one beside it, and a date is one that they name or the day beside it. So this program is no judge
of a difference that needs any other value, or a third row in one table.

```sh
python evidence/small.py ROOM 200 6
```

## Does it invent differences?

The authors of [VeriEQL](https://github.com/VeriEQL/VeriEQL) collected 397 pairs of queries from the tests of Apache Calcite. In each pair both should give the same rows.
[`equal.py`](equal.py) asks `sin same` and runs both queries on the rows that it shows.

| Of 397 pairs | |
| --: | --- |
| 320 | the same |
| 20 | they differ, and DuckDB gives different rows for each of them |
| 29 | not compared: nearly always because no rows were found for which the query returns anything |
| 28 | DuckDB does not run them |

Eight of the 20 take an average of whole numbers for a whole number, as Calcite does and DuckDB does not. Three have lost a `DISTINCT` on their way into
the collection. The others come from an empty sum (0 or NULL), a space at the end of a text, names that mean something else inside a subquery, and subtotals.

```sh
python evidence/equal.py ROOM
```

## Does it find known mistakes?

**26 bug fixes of public projects.** Somebody noticed that a report was wrong and repaired it. We reduced each of them to one query before the repair and one after it, and asked `sin same`.
The first time it found 14, called 6 "the same" and did not check 6. Then we repaired `sin`, and it finds all 26, with one to six rows. The first number says what to expect
from a tool that has not seen your mistakes, the second one only that we have learned from these. [The list](repairs.md)

**16 planted mistakes in the SQL of a small shop.** The shop has 43 tests. `sin check` sees 4 of the mistakes, because a wrong number that keeps every promise is no
broken promise. `sin check --against` compares with the SQL before the mistake and shows all 16. We knew them while we wrote it, so that is a test and no measurement.

**The 27 incremental examples of the dbt documentation.** `sin` checks 25 of them. 14 lose late rows, 11 stay empty for ever if the source was empty at the first run, and none
notices a deleted row. [The list](patterns.md)

## Projects that it has never seen

Eighty public dbt projects that build on DuckDB, [found by a search](projects.md) and dealt out into two halves. We learned from the first half: we read what `sin` says there, and repaired it.
Nobody looked at the second half before the 28th of December. Then `sin` was asked once, and these are its answers.

| | Learning | Never seen |
| --- | --: | --: |
| Projects | 40 | 40 |
| Models that dbt builds | 411 | 403 |
| of them checked | 387 | 392 |
| and incremental | 12 | 21 |
| Models with a ✗ | 10 | 10 |
| with a ? and no ✗ | 120 | 106 |
| with neither | 257 | 276 |
| ✗ because a test can fail | 6 | 5 |
| ✗ because of a later run | 5 | 10 |
| ? because a test can fail | 99 | 99 |
| ? because of a later run | 53 | 61 |
| ? because the order of the rows decides | 70 | 52 |
| ? for another reason | 3 | 21 |

Of the 11 models that were not checked, five are random or take a sample, and six read a table that dbt does not know. And 84 of the 392 read no data at all, so there was little to check.

**Can it happen, and would it matter?** Two AI models of two makers (Claude Fable and GPT Astra) have read every ✗ of the second half and thirty of its questions, drawn by lot. They had the project and its data,
and neither saw what the other one said.

| Both say | 15 ✗ | 30 ? |
| --- | --: | --: |
| It can happen | 10 | 11 |
| It cannot | 2 | 12 |
| They disagree, or one of them does not know | 3 | 7 |
| It would matter if it did | 14 | 24 |

- **We missed our bar.** At most one ✗ in ten may be something that cannot happen, we had written, and here it is two of 15. `sin` was repaired because of the five in doubt, and one of them is left.
- **Eight of the 15 are one mistake.** Eight tables of one project take old versions in again at every later run. Its manual knows that and asks for a full refresh.
- **Many questions are about something that never happens there**, such as a value that this source does not have. `sin` cannot know that. For 14 of the thirty it names a promise that would settle it.
  Both readers call it a good one 8 times and a misleading one 4 times.
- **It does not see everything.** The readers noticed two mistakes on the way of which `sin` says nothing: a test that can never fail, because it asks for names that the data spell in another way, and a
  model that lists other things than its name says. For those somebody has to know what is meant.

## Does it see what a change moves?

[`changes.py`](changes.py) changes one thing in one model: a `left join` becomes an `inner join`, a `sum` becomes a `max`, a `<` becomes a `<=`. A hash chooses the place. And it takes the last commits of each project that have
changed a model. dbt builds both versions on the data of the project, and shows which tables have moved. `sin check --against` sees no data. What does it say about the changes that moved a table?

| | Learning, edits | commits | Never seen, edits | commits |
| --- | --: | --: | --: | --: |
| Compared | 94 | 16 | 102 | 18 |
| Moved a table | 50 | 5 | 61 | 8 |
| and `sin` shows it | 44 | 5 | 58 | 7 |
| and `sin` does not check it | 6 | 0 | 3 | 1 |
| and `sin` says that nothing has moved | 0 | 0 | 0 | 0 |

The same for each table: in the second half 102 tables moved, `sin` shows 92 of them and does not check 10. It called none of them the same. In the first half it did so once, because a test of that project stops
dbt before it comes to that table. Now it says so.

**Do the tests of the project notice it?** These are the changes that moved a table, and who told.

| | Both | Only `sin` | Only the tests | Neither |
| --- | --: | --: | --: | --: |
| Learning, 50 edits | 8 | 36 | 1 | 5 |
| 37 of them have a test in reach | 8 | 24 | 1 | 4 |
| Learning, 5 commits | 1 | 4 | 0 | 0 |
| 4 of them have a test in reach | 1 | 3 | 0 | 0 |
| Never seen, 61 edits | 5 | 53 | 1 | 2 |
| 29 of them have a test in reach | 5 | 22 | 1 | 1 |
| Never seen, 8 commits | 0 | 7 | 0 | 1 |
| 4 of them have a test in reach | 0 | 4 | 0 | 0 |

They say who tells you that something has moved, not who finds more mistakes: `sin` gets the old SQL and shows every move, also one that was meant, while a test fails only if a promise is broken.

**Are the others true?** In the second half `sin` also shows 21 tables that did not move, because the data of today have no rows for it. We gave dbt the rows that `sin` shows. It makes both tables for 18 of them. The other three come from one commit that
reads the same files with other options. `sin` took those for other files, so what it shows there cannot happen. We had written that each of them has to be true, so here we missed our bar as well.
Now the report says so beside the change.

## Can somebody break it who wants to?

Yes. Three AI models of three makers (Claude Fable, GPT Astra, Gemini Neon) got the tool, a folder of their own and one order: prove that it is wrong. They wrote models with a known truth
and judged every answer. Since the fourth round we ask for two kinds: models as people write them every day, and nasty ones that are built to deceive.

| Round | Answers judged | wrong or misleading |
| --- | --: | --: |
| 1 and 2, 27 December | nobody counted the right ones | |
| 3, 27 December | 202 | 68 |
| 4, 28 December, ordinary models | 136 | 24 |
| 4, 28 December, nasty models | 116 | 42 |
| 5, 28 December, ordinary models | 153 | 20 |
| 5, 28 December, nasty models | 86 | 19 |
| 6, 28 December, ordinary models | 86 | 12 |
| 6, 28 December, nasty models | 66 | 14 |
| 6, 28 December, pairs of queries for `sin same` | 59 | 2 |

The sixth round has only two reviewers. The quota of Neon was used up before it had judged anything, and we did not put another model in its place. It had written 19 ordinary
models by then, each with the truth in its first line. `sin` gives that answer to 18 of them, and asks a question about the last one where Neon had written that it is wrong.

They look for what is wrong, so this does not say how often `sin` is wrong about your models. After each round we repaired it. What they found is in the tests now, with the truth
in the first line of each model: [`tests/attic`](../tests/attic) has 194 models, [`tests/strangers`](../tests/strangers) has 361, all of the fourth round and what the fifth has found,
and [`tests/rentals`](../tests/rentals) has the 270 of the sixth. `cargo test` asks for every one of them. Seven answers are still wrong, and the first lines of these models say so. We have read the logs since round 3: nobody had looked into the code or our notes.

## How fast is it?

The models of the public projects, four at a time. When the first half was measured for the last time, the laptop had more than twice as much to do as it has threads. So the
first column is about a busy machine.

| | Learning | Never seen |
| --- | --: | --: |
| Models | 387 | 392 |
| Time | 34 min | 13 min |
| Seconds for a model | 5.3 | 2.0 |
| in the project in the middle | 2.6 | 1.0 |
| Databases in a second | 7,900 | 19,800 |
| The slowest project | 17.2 min for 113 models | 3.6 min for 42 models |

A model gets about ten seconds of processor time, and as much again for what comes from the sources. So a slow one is checked with fewer databases, and the report says with how many.

## What this does not show

- **Whether `✓` is right about large tables.** It is no proof. [What ✓ does not say](../docs/how-it-works.md#what--does-not-say)
- **How it does at your company.** Public projects that build on DuckDB are small, and many are exercises.
- **What people think of it.** We wrote the tool, the rules and these pages, with a lot of help from AI models. The reviewers were AI models too.
  Nobody else has used it yet. If you do, [tell us what it got wrong](https://github.com/fyrr-ai/heresy/issues/new?template=confession.yml).
