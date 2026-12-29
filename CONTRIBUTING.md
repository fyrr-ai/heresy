# Contributing

Thank you for helping. NULL would say it too, but NULL does not compare well with others.

## `sin` was wrong

Nothing helps more than that. `sin` was wrong if

- it said ✓ or nothing, and you know rows that break the model,
- it showed a table, and dbt builds another one from the same rows,
- it said ✗, and the SQL is right,
- it said "not checked", and the SQL is nothing special.

Open a [confession](https://github.com/fyrr-ai/heresy/issues/new?template=confession.yml) with the smallest model that
shows it. Make up new names for your tables, and never paste real data.

## A model for the attic

[`tests/attic`](tests/attic) is a dbt project full of things that nobody should do, and of a few that only look like it. The
first line of each model says what has to come out:

```sql
-- wrong: a customer who moved is there twice
-- open: two sales in the same second
-- watches the data: a click may have no page
-- fine: these are sales without a delivery. A delivery that is not there cannot be counted twice.
-- not checked: a hook deletes rows
```

If `sin` was wrong about yours, put it there with the right word in front, and its tests into
[`tests.yml`](tests/attic/models/tests.yml). `cargo test attic` fails until `sin` says the same.

## Check your change

```sh
python3 -m venv .venv && .venv/bin/pip install dbt-core==1.12.8 dbt-duckdb==1.12.0
export PYTHON=$PWD/.venv/bin/python DUCKDB=$(command -v duckdb)
cargo test
```

That takes a quarter of an hour with 20 threads, and an hour with 4. There are no unit tests: the real dbt builds whole projects, and the real `sin` reads them.
With dbt 2 (`pip install dbt==2.0.20 duckdb==1.5.4 pyyaml`) run `cargo test -- dbt_agrees each_model every_unit_test`. The others know what dbt 1 says.
Three of the tests are special:

- `dbt_agrees` takes every example of a report, and more databases and later runs by lot. It lets dbt do the same, and compares every table and
  every failed test.
- `every_unit_test_that_it_writes_passes_in_dbt` lets dbt run what `sin mutate --yaml` has written for the whole attic.
- `the_pages_show_what_sin_says` compares the examples in the README and in `docs` with what `sin` prints now. If you have
  changed the output, copy the new one there.

For the [ClickHouse adapter](docs/clickhouse.md), run the [shop](tests/shop) in a separate Python environment.
The test builds it with dbt-clickhouse and compares the tables and test failures against the predictions from `sin`.
It runs the ClickHouse engine in process with chDB. The HTTP bridge binds to loopback for the duration of the test.

```sh
python3 -m venv .tools
.tools/bin/pip install dbt-core==1.12.8 dbt-clickhouse==1.10.4 chdb-core==26.11.1 duckdb==2.0.1
cargo build
SIN=$PWD/target/debug/sin .tools/bin/python tests/clickhouse.py
```

The pictures are made by code too: `uv run docs/art/banner.py` and `uv run docs/art/friends.py`.

For a larger change, open an issue first. Somebody may be about to step into the same puddle.
