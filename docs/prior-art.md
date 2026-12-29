# Who else does this

Before `sin` was written, we looked for a tool that already does it, and three AI models of different makers looked on their own.
That was on 27 December 2026. There is a tool for nearly every part of it, and some do their part better. If you know
one that is missing here, [tell us](https://github.com/fyrr-ai/heresy/issues).

## You may want something else

| If you want | Take |
| --- | --- |
| a proof, for tables of any size | [sverify-dbt](https://github.com/AlexanderNenninger/sverify), [sqlassert-dbt](https://github.com/polvoazul/sqlassert) |
| a proof that two queries are equal | [sqleq](https://github.com/datadog-labs/sqleq), which builds on [SQLSolver](https://github.com/SJTU-IPADS/SQLSolver) and [QED](https://github.com/qed-solver/prover) |
| the same with a solver, for tables of up to so many rows | [Tupleproof](https://github.com/hemangopal06/tupleproof), [VeriEQL](https://github.com/VeriEQL/VeriEQL) |
| rules of your own for a query on PostgreSQL or PrestoDB | [SQLaws](https://github.com/iankressin/SQLaws) |
| to test the functions and triggers of PostgreSQL | [SqlProof](https://github.com/alialavia/sqlproof) |
| to know whether the data of today are right | the tests of dbt, [Elementary](https://github.com/elementary-data/elementary), [Soda](https://github.com/sodadata/soda-core) |
| to see what a change does to your real data | [Recce](https://github.com/DataRecce/recce), [dbt-audit-helper](https://github.com/dbt-labs/dbt-audit-helper) |
| incremental tables that remember what they have loaded | [SQLMesh](https://github.com/SQLMesh/sqlmesh), instead of dbt |

`sin` looks for the data that break your SQL before you have them, and it runs the SQL instead of reasoning about it.

## The closest ones

**[sverify-dbt](https://github.com/AlexanderNenninger/sverify)** reads a dbt project as we do: the tests on the inputs are the assumptions,
the tests on the model are the claims, and it names the tests that are missing on the sources. We did not invent that. What it accepts, it proves for tables
of any size, in Lean, and `sin` cannot do that. In return it has to know every function that you use, leaves singular tests to dbt, and checks an incremental
model as its full refresh. `sin` runs what DuckDB runs, shows rows, and goes through the later runs.

**[DataAutopsy](https://github.com/GabrielCristian420/DataAutopsy)** runs incremental dbt models on DuckDB, batch by batch, and compares the table with a full refresh.
You write the batches, the model reads one source without a join, and it runs them through dbt itself. `sin` makes up what happens, for models with joins and with
models before them, and sends the statements of dbt-duckdb without dbt.

**[fixwitness](https://github.com/batrarishab14/fixwitness)** and **[SQLCountercase](https://github.com/MOULAYID/sqlcountercase)** compare two versions of a dbt model on made-up data and show a small input
on which they differ, as `--against` does. fixwitness also does this for pandas and Spark, and writes the unit test. SQLCountercase runs in SQLite and saves
what it has found, so that you can replay it.

**[dbtmutant](https://github.com/SlateGitOrg/dbtmutant)** and **[dbt-saboteur](https://github.com/johnmikel/dbt-saboteur)** plant mistakes into dbt models and count which ones your tests notice, on the
rows that you have. `sin mutate` does it on rows that you could have, so a mistake that shows on no row of today still counts.

**[GRAINGUARD](https://github.com/rohitchaurasia195-web/GRAINGUARD)**, **[Cardinal](https://github.com/PCalvanelli/cardinal)** and **[grainlint](https://github.com/e-gregory/grainlint)** find joins that repeat rows by reading the SQL. That is
faster, nothing has to be built, and grainlint shows it while you type. They need to know the keys of your tables.

**[etl-replay](https://github.com/jcourduvelis/etl-replay)** builds a dbt project with shuffled seeds, to see whether the order of the rows matters, and
**[pg_disorder](https://github.com/viralpraxis/pg_disorder)** shuffles what PostgreSQL returns.

**The unit tests of dbt** check a model on rows that you have thought of. `sin` thinks of the rows, and writes them down as unit tests.

## What is new here

As far as we know, two things:

- Going through what can happen between two runs of an incremental dbt model, with data that nobody had to write, and showing a short story that
  ends with a wrong table.
- Computing all small databases with one query, in the engine that runs the model anyway.

## Where the ideas come from

- **A state, a step, an invariant, a trace:** [Yu, Manolios and Lamport](https://doi.org/10.1007/3-540-48153-2_6), who wrote TLC for TLA+ (1999).
- **Most mistakes show in a small example:** Daniel Jackson and [Alloy](https://alloytools.org). [ADUSA](https://doi.org/10.1109/ASE.2008.34) used Alloy to make all small databases for a query and ran it on a real one (2008).
- **Many databases in one table:** [Antova, Koch and Olteanu](https://doi.org/10.1145/1247480.1247559) (2007), and [MCDB](https://doi.org/10.1145/1376616.1376686) (2008).
- **Which values matter:** [Wolper](https://doi.org/10.1145/512644.512661) (1986) on programs that only pass their data on, [Qex](https://doi.org/10.1007/978-3-642-17511-4_24) (2010) on rows that make a query return something, and [XData](https://doi.org/10.1109/ICDE.2011.5767876) (2011) on rows that show a mistake in a query.
- **Planted mistakes in SQL:** [Tuya, Suárez-Cabal and de la Riva](https://doi.org/10.1016/j.infsof.2006.06.009) (2007).
- **Turning the rows around:** SQLite has [a switch](https://sqlite.org/pragma.html#pragma_reverse_unordered_selects) for it.
- **An incremental table must be what a full computation gives:** [DBSP](https://arxiv.org/abs/2203.16684) (2022) proves it for SQL that a machine makes incremental. dbt lets you write that part yourself, so somebody has to check it.
