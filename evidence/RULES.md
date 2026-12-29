# Rules of measurement

Written on 27 December 2026, before any of these measurements was made. Rules 6 to 9 came a day later, before anything of theirs was counted.
A number in the README comes from a run under these rules. A change after a result was seen is listed at the end.

`sin` was repaired again and again while we tried it on examples. An example that led to a repair says nothing about the next one. So every number
here comes with the binary that made it, and with the answer to the question whether `sin` had met the example before.

## 1. Is every counterexample true?

Counterexamples and databases in which nothing was wrong, drawn by lot, are replayed without our tool: a script fills the tables, real dbt builds
the model and runs its tests, the event happens, dbt runs again. Every table has to be the one that `sin` predicted, row for row, and the same tests have to fail.
That is done for the projects of our tests, and for every ✗ in the public projects of rule 2.
**Bar:** all of them. One difference is a bug, and it is fixed or reported.

## 2. What does it say about projects that it has not seen?

Public dbt projects that build on DuckDB without credentials, chosen by a search that is written down in [projects.md](projects.md) before the first run. Half of them are for
learning, the other half is run once, with the finished binary. Reported for each half: models, models and tests that could not be checked and why, ✗ and ? apart, time.
Every ✗ and thirty ? drawn by lot are read by two reviewers of different model families, who answer: can this happen, and would it matter? Where the two disagree, that is reported.
**Bar:** at most one ✗ in ten that cannot happen.

## 3. Which known mistakes does it find?

- The real bug fixes of our blind trial: the query before and after the fix. `sin same` has to find a difference, without any data. Reported: how many, and how many rows
  the example needs. They were used in earlier experiments, never for this tool.
- The 16 planted mistakes in the SQL of a small shop: which does `sin check` notice with the 43 tests that the project has, and which does `sin same` notice.
- The incremental examples of the dbt documentation, listed in [patterns.md](patterns.md) with their source before the run: what does each survive?

## 4. Two that are equal

Pairs of queries that are said to be equal, from a public collection. Every reported difference is replayed by hand in DuckDB.
**Bar:** no reported difference that is not one.

## 5. Speed

States per second and seconds per model for the projects of rule 2, on the machine described there.

## 6. Does it see what a change moves?

[`changes.py`](changes.py) changes one thing in one model of a public project: a join, an aggregate, a comparison, a number. The list is in the script. A hash puts all places in an order, so
nobody chooses, and the first three that dbt can build are taken in each project, if they are among the first nine. If the history of the project has commits that change models, the last three that can
be built are taken as well, again out of nine. Of a commit only the SQL of models counts that were there before: new files, macros, settings and seeds are left out.
Two parties say which tables move. dbt builds both versions on the data of the project, and all tables are compared. `sin check --against` sees no data.
Reported, for the learning half and the measuring half apart: of the tables that moved, those that `sin` shows, those that it does not check, and those of which it says that they are the same.
**Bar:** none that moved and is called the same, unless the data of the project break one of its own tests. `sin` may show a table that did not move, because the data of today
need not have the rows for it. Twenty of those are replayed in dbt, and each has to be true.

The tests of the project are asked as well: `dbt test` on the changed model and on everything behind it, unit tests included, with the change and without it. They
notice a change if a test that passes without it fails, warns or stops with it. Reported for the changes that moved a table: how many are seen by both, only by `sin`, only by
the tests, and by neither. Then the same for those changes that have a test in reach. There is no bar. The numbers are told, whatever they are. They say who tells you
that something has moved, not who finds more mistakes: `sin` gets the old SQL and shows every move, also one that was meant, while a test fails only if a promise is broken.

## 7. Does it miss what a slow and simple program finds?

[`small.py`](small.py) writes pairs of queries by lot, one thing changed in each pair, and fills their tables with every database of up to two rows a table, or with 2,000 by lot if there are more. It
runs both queries on one database after the other. It shares no code with `sin`. Two hundred pairs with each of three numbers for the lot that were not used before.
**Bar:** no difference that only the slow program finds, and no difference of `sin` that is not true.

## 8. Does TLC say the same?

[Kiosk.tla](tla/Kiosk.tla) describes ten ways to load a table by hand, from what they mean. [kiosk.py](tla/kiosk.py) asks TLC and `sin` what each of them survives.
**Bar:** no difference.

## 9. Can somebody break it who wants to?

Three AI models of three makers get the tool, a folder of their own and the order to prove that it is wrong. They write dbt models with a known truth and judge every answer of `sin`.
Reported for each round: how many answers they judged, and how many of these were wrong or misleading. Then the tool is repaired, and the next round starts with new models.
There is no bar. The numbers of the last round are told, whatever they are.

## Changes after a result was seen

- **Rule 1** asked for counterexamples only. Then ✓ is never put to the test, so databases drawn by lot were added. If a table depends on luck, as with
  `limit 1` without an order, there is nothing to compare, and the database is left out.
- **Rule 1, the examples of the reports.** The script took its databases by lot, so an example of a report was replayed only by chance. Since the evening of 28 December it
  takes every example, and one or more by lot. That showed three things that `sin` did not say: that the rows of an example give another table in another order, that dbt stops at
  a test which asks for a column that is not there, and which of five files called `*.parquet` was meant. All three are repaired.
- **Rule 1, calendars.** Some macros ask DuckDB for the number of days until today while dbt compiles. On another day dbt makes another table, so three calendars of the second half were not the same.
  For these models the script now takes the SQL that dbt had compiled before, the same that `sin` has read.
- **Rule 2** asked two reviewers to read every finding. The learning half has more than 200 questions, so it is every ✗ and thirty ?.
- **Rule 2, after the measurement.** The bar was missed: of the 15 ✗, both readers say about two that they cannot happen, and they disagree about three more. So `sin` was repaired
  again. A finding is no ✗ if a test on the way had to be left out. A key can be a whole number in one table and a floating point number in the other. A key that an expression makes, as
  `md5(nullif(name, ''))`, can be NULL, and now `sin` says so. An ordinary day has no empty texts. And `would hold if` never stands there with nothing behind it. Of the five ✗
  one is left. The numbers are still those of the binary that was measured. The second half is not measured again, because nobody could call it unseen any more.
- **Rule 3, the bug fixes.** We had written 24, because 24 had been given to authors. 26 have a repaired version, and all 26 were used. The first run, on 27 December (SHA-256 of the
  binary `70ea1b33…`), showed a difference in 14, said "the same" about 6 and did not check 6. Then `sin` was repaired because of what these cases showed, and it finds all 26. The first
  result is the honest one. Twice a later repair lost one of them for some hours, and we noticed because all 26 are asked again before anything counts.
- **Rule 3, the examples of incremental models.** We had also written "and of public tutorials". They repeat those of the documentation, so only these are used. Nothing had been run.
  Two examples had been put together with others that lack their `coalesce`. The table showed that it matters, and they became models of their own.
- **Rule 4.** We had written "and refactorings of our own". Rule 7 does that better, because nobody chooses the pairs. Nothing had been run. The first run found a
  difference that was none (pair 321), and `sin` was repaired. Two pairs differed only because we had given a column of Calcite the wrong type, and we corrected that.
- **Rule 6.** The learning half did what it is for. It showed a crash, tests that were not asked although their models had changed, and several changes that `sin` called "the same" though
  they moved a table. They hid behind a branch deep in a `case`, values that it had never tried, ties, and a value that it had put aside too early. All of that is repaired, and
  most of what `sin` does today to reach every branch comes from there. The measuring half was not opened before that was finished.
- **Rule 6, the tests of the projects.** This part was added on 28 December, after the learning half had been run and before the measuring half was opened.
- **Rule 6, the tables that did not move.** Not twenty of those that `sin` shows are replayed in dbt, but all of them. In the second half three of 21 are not true, and the
  bar says that each has to be. They come from one commit that reads the same files with other options. `sin` still takes those for other files, but now the report says so.
