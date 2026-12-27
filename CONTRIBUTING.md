# Contributing

Thank you for helping. NULL would say it too, but NULL does not compare well with others.

## A wrong number got through

This is the most useful thing you can bring. Open a
[confession](https://github.com/fyrr-ai/heresy/issues/new?template=confession.yml) with the smallest
program that shows it, a few rows, the number you got and the number you expected. A right number
that was refused is a bug as well.

## A new sin

A sin is a mistake that SQL runs without a word and that is wrong whatever its author meant. It needs
two files in [`examples/sins`](examples/sins):

- `name.sql` brings its own rows, runs alone in DuckDB and prints the wrong number.
- `name.each` makes the same mistake in Heresy.

If `sin check` refuses it, add it to the table in the [README](README.md). If it says `fine`, even
better: you found a bug.

## A new database

Everything that differs between databases is in [`src/db`](src/db). The trait in [`mod.rs`](src/db/mod.rs)
asks 107 questions, for example how to divide two numbers and where a missing value is sorted.
[`duck.rs`](src/db/duck.rs) and [`click.rs`](src/db/click.rs) answer them. For a new database:

1. Write one more file that answers all of them. There are no defaults, so a missing answer does not
   compile.
2. Put the list of its functions beside it, like [`duck.txt`](src/db/duck.txt).
3. Add it to `ALL` in `mod.rs`. Nothing else in the compiler has to know about it.
4. Teach the tests to start it.

We tried this once with Postgres 17. Most of the tests passed, but nobody maintains it, so it is not here.
We have not tried Snowflake or Databricks. Databricks writes names in backticks, and for that the trait
needs one more question.

## Check your change

```sh
cargo install --path .         # builds the compiler and installs `sin`
export DUCKDB=$(command -v duckdb) CLICKHOUSE=$(command -v clickhouse)
python3 tests/all.py           # the compiler; needs DuckDB 2.0, ClickHouse 26.8 and Z3
python3 tests/readme.py        # runs everything that the README shows and compares it
```

The tests of the compiler take a few minutes. `python3 tests/all.py duck` runs one part, the others are `click`,
`functions`, `reference`, `strict` and `planted`. The last one puts faults into the compiler on purpose and
fails if the tests do not find them.

`python3 tests/readme.py --write` puts new outputs into the README. The pictures are made by code
too: `uv run docs/art/banner.py`, `friends.py`, `charts.py` and `demo.py`.

For a larger change, open an issue first. The language is young and may be about to bite the same spot.
