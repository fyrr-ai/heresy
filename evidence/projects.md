# Projects that it has not seen

How they are chosen. Written on 2026-12-27, before the first search. `projects.py` does all of it.

1. One question to the code search of GitHub: `type: duckdb filename:profiles.yml`. It answers with 1,000 files at most. Every public repository among them counts once, forks do not.
2. The repositories are put in the order of the SHA-256 of their full names, so nobody chooses.
3. They are tried in that order until 80 projects are taken. A project is taken if real dbt builds at least three of its models here: dbt 1.12 with dbt-duckdb 1.12, in a sandbox without a network, without credentials, with nothing but what is in the repository. The profile is replaced by one of ours. Repositories of more than 300 MB, with Python models, or whose models are mostly those of a project taken before are left out. The reason is written down for each one that is not taken.
4. The projects taken are dealt out in turn. The first, third, fifth … are for learning: we read what the tool says there, and repair the tool. The second, fourth, sixth … are for measuring: they are run once, with a binary whose SHA-256 is written down, and nobody looks at them before.
5. A number in the README comes from the second half only.

What counts: the models that dbt has built. For each: checked or not and why, what is wrong (`✗`), what is open (`?`), and the time. Every `✗` is repeated with real dbt, and two reviewers from different families of models say about each finding whether it can happen and whether it would matter.

## What came of it

The search found 823 repositories, and 626 of them were tried. [projects.jsonl](projects.jsonl) has the 80 that were taken, with the commit of each. These were not:

| Repositories | |
| --: | --- |
| 254 | fewer than three models build, mostly because the raw data are not in the repository |
| 117 | no project with a profile for DuckDB |
| 71 | fewer than three models |
| 42 | dbt cannot read it |
| 15 | Python models |
| 13 | a copy of a project that was taken before |
| 12 | larger than 300 MB |
| 22 | gone, cannot be cloned, a package cannot be installed, or `dbt docs` fails |

## What changed

Changed on the same day, before our tool had seen any of them: the third point ended with "or 400 repositories have been tried". The first 18 repositories showed that the raw data of most projects are not in the repository, and that one in nine can be built. So all repositories are tried.
