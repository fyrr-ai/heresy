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

## Check your change

```sh
cargo test                     # the compiler
python3 tests/readme.py        # runs everything that the README shows and compares it
```

`python3 tests/readme.py --write` puts new outputs into the README. The pictures are made by code
too: `uv run docs/art/banner.py`, `uv run docs/art/friends.py` and `uv run docs/art/demo.py`.

For a larger change, open an issue first. The language is young and may be about to bite the same spot.
