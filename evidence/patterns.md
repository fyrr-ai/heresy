# The incremental examples of the dbt documentation

Many incremental models start as a copy of an example. What does each example survive?

| Example | nothing happens | a day goes by | the first rows | a newer row | a row of the same date | a late row | a row changes and gets a newer date | a row changes | a row is deleted |
| --- | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: |
| `active_users` | ✓ |  | ✓ | ✓ | ✓ | ? | ? | ? | · |
| `append_everything` | ✗ |  | ✓ |  |  |  |  |  |  |
| `append_from_newest` | ✗ |  | ? |  |  |  |  |  |  |
| `append_from_newest_coalesce` | ✗ |  | ✓ |  |  |  |  |  |  |
| `append_newer` | ✓ |  | ? | ✓ | ? | ? | ? | · | · |
| `append_newer_date` | ✓ |  | ? | ✓ | ? | ? | ? | · | · |
| `append_newer_key` | ✓ |  | ? | ✓ |  | ? |  | · | · |
| `customers_of_today` | ✗ |  | ✓ |  |  |  |  |  |  |
| `delete_insert_everything` | ✓ |  | ✓ | ✓ |  |  | ✓ |  | · |
| `delete_insert_newer` | ✓ |  | ? | ✓ | ? | ? | ✓ | ? | · |
| `delete_insert_some_users` | not checked | | | | | | | | |
| `events_of_three_days` | ✓ |  | ? | ✓ | ✓ | ? 3 days | ? | ? | · |
| `last_seen` | ✓ | ✓ |  | ✓ | ✓ | ✓ | ? | ? | · |
| `last_seen_and_today` | ✓ | ✓ |  | ✓ | ✓ | ✓ | ? | ? | · |
| `last_seen_two_days` | ✓ | ✓ |  | ✓ | ✓ | ? | ? | ? | · |
| `merge_everything` | ✓ |  | ✓ | ✓ |  |  | ? |  | · |
| `merge_from_newest` | ✓ |  | ? | ✓ | ✓ | ? | ✓ | ? | · |
| `merge_from_newest_coalesce` | ✓ |  | ✓ | ✓ | ✓ | ? | ✓ | ? | · |
| `merge_newer` | ✓ |  | ? | ✓ | ? | ? | ✓ | ? | · |
| `merge_newer_deduplicated` | ✓ |  | ? | ✓ | ? | ? | ✓ | ? | · |
| `merge_newer_key` | ✓ |  | ? | ✓ |  | ? |  | ? | · |
| `merge_some_columns` | not checked | | | | | | | | |
| `merge_three_days` | ✓ |  | ? | ✓ | ✓ | ? 3 days | ✓ | ? | · |
| `overwrite_created_days` | ✓ |  | ✓ | ✓ |  |  | ? |  | · |
| `overwrite_every_day` | ✓ | ✓ |  | ✓ | ✓ | ✓ | ? | ? | · |
| `overwrite_two_days` | ✓ | ✓ |  | ✓ | ✓ | ? | ? | ? | · |
| `users_aggregated` | ✓ |  | ✓ | ✓ |  |  | ? |  | · |

Everything but ✓ means that the table is wrong after the next run. `✗` is wrong for everybody. With `?` only you know whether it can happen,
and `·` is what almost no incremental model survives. An empty cell: that cannot happen to this model, or the table is wrong even if nothing
happens.

- **Four add everything, or the newest rows, once more on every run.** One of them is in the documentation as a warning.
- **Eleven stay empty for ever if the source was empty at the first run.** `max()` of no rows is NULL, and nothing is newer than NULL.
  `coalesce(max(…), '1900-01-01')` repairs that, and three examples have it.
- **Five lose a row that has the same date as the newest one**, because they ask for `>` and not for `>=`.
- **Fourteen lose late rows.** Two of these look back three days, and lose what is later than that.
- **None of the 25 notices that a row was deleted.**
- **Two are not checked.** `delete_insert_some_users` narrows the later run with `incremental_predicates`, and `merge_some_columns` updates only the columns that
  `merge_update_columns` names. `sin` does not know these settings yet, and it says so.

The documentation is not wrong. It [says itself](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/materializations/materializations-guide-4-incremental-models.md?plain=1#L143)
that late rows "never make it to our model" and that incremental models "inevitably drift from the source data over time", and it recommends
a full refresh now and then. The table says what each example leaves to you.

## How it was made

The [source of the documentation](https://github.com/dbt-labs/docs.getdbt.com) is public. At commit `37b5501` of 24 December 2026 it has 134
pieces of code that contain `is_incremental()` or make a model incremental. 57 of them are SQL that can run. Many are the same but for
their names, so they became 27 models in [`patterns/`](patterns). The list was made before `sin` ran on any of them. One thing changed
later: two examples had been put together with others that lack their `coalesce`, and the table showed that it matters.

- **What we changed.** They share a few tables, so names of tables and columns differ from the original. Types and functions that DuckDB does
  not have are replaced. `insert_overwrite` of a partition is `delete+insert` with the partition as the key. `my_slow_function` is `md5`.
- **What we added.** Every key is unique and never NULL, and every row has its date, because the examples take that for granted. Only the
  example that removes duplicates gets duplicates.
- **What `sin` assumes.** A source keeps its rows. A few of these examples are meant for a table that is emptied after each load.

Real dbt agrees: `python tests/replay.py evidence/patterns 12` replays 324 databases and 300 later runs, 127 of which leave a wrong table, and
dbt disagrees 0 times.

| Example | Where it is from |
| --- | --- |
| [`append_everything`](patterns/models/append_everything.sql) | [incremental-strategy:173](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/build/incremental-strategy.md?plain=1#L173), [bigquery-partitioning-and-clustering:116](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/bigquery-partitioning-and-clustering.md?plain=1#L116), [fabric-configs:197](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/fabric-configs.md?plain=1#L197), [vertica-configs:32](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L32), [vertica-configs:76](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L76), [vertica-configs:124](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L124) |
| [`append_newer`](patterns/models/append_newer.sql) | [unit-tests:383](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/build/unit-tests.md?plain=1#L383), [glue-setup:297](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/glue-setup.md?plain=1#L297), [this:27](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/dbt-jinja-functions/this.md?plain=1#L27), [databricks-incremental-models:63](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/databricks-incremental-models.md?plain=1#L63), [fabricspark-configs:56](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/fabricspark-configs.md?plain=1#L56), [glue-configs:50](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/glue-configs.md?plain=1#L50), [spark-configs:87](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/spark-configs.md?plain=1#L87), [trino-configs:210](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/trino-configs.md?plain=1#L210) |
| [`append_from_newest`](patterns/models/append_from_newest.sql) | [idempotence:54](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/idempotence.md?plain=1#L54) |
| [`append_from_newest_coalesce`](patterns/models/append_from_newest_coalesce.sql) | [incremental-models:61](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/build/incremental-models.md?plain=1#L61) |
| [`append_newer_date`](patterns/models/append_newer_date.sql) | [firebolt-configs:297](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/firebolt-configs.md?plain=1#L297) |
| [`append_newer_key`](patterns/models/append_newer_key.sql) | [vertica-configs:176](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L176) |
| [`merge_newer`](patterns/models/merge_newer.sql) | [4-lambda-views:37](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/how-we-handle-real-time-data/4-lambda-views.md?plain=1#L37), [materializations-guide-4-incremental-models:123](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/materializations/materializations-guide-4-incremental-models.md?plain=1#L123), [ibm-db2-setup:194](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/ibm-db2-setup.md?plain=1#L194), [fabric-configs:181](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/fabric-configs.md?plain=1#L181), [ibm-db2-config:105](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/ibm-db2-config.md?plain=1#L105), [trino-configs:245](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/trino-configs.md?plain=1#L245) |
| [`delete_insert_newer`](patterns/models/delete_insert_newer.sql) | [ibm-db2-config:124](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/ibm-db2-config.md?plain=1#L124), [trino-configs:225](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/trino-configs.md?plain=1#L225) |
| [`merge_newer_deduplicated`](patterns/models/merge_newer_deduplicated.sql) | [2-incremental-patterns:44](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/how-we-handle-real-time-data/2-incremental-patterns.md?plain=1#L44) |
| [`merge_from_newest`](patterns/models/merge_from_newest.sql) | [idempotence:73](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/idempotence.md?plain=1#L73), [redis-configs:33](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/redis-configs.md?plain=1#L33) |
| [`merge_from_newest_coalesce`](patterns/models/merge_from_newest_coalesce.sql) | [2-choosing-incremental-or-snapshots:108](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/best-practices/how-we-handle-cdc/2-choosing-incremental-or-snapshots.md?plain=1#L108) |
| [`merge_three_days`](patterns/models/merge_three_days.sql) | [state-aware-setup:219](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/deploy/state-aware-setup.md?plain=1#L219) |
| [`merge_newer_key`](patterns/models/merge_newer_key.sql) | [lag-tolerance:141](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/lag-tolerance.md?plain=1#L141) |
| [`merge_everything`](patterns/models/merge_everything.sql) | [aws-iceberg-support:178](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/build/iceberg/adapters/aws-iceberg-support.md?plain=1#L178), [exasol-configs:133](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/exasol-configs.md?plain=1#L133), [oracle-configs:83](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/oracle-configs.md?plain=1#L83), [vertica-configs:237](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L237) |
| [`delete_insert_everything`](patterns/models/delete_insert_everything.sql) | [fabric-configs:209](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/fabric-configs.md?plain=1#L209), [vertica-configs:347](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L347) |
| [`merge_some_columns`](patterns/models/merge_some_columns.sql) | [vertica-configs:296](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/vertica-configs.md?plain=1#L296) |
| [`active_users`](patterns/models/active_users.sql) | [incremental-models:135](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/build/incremental-models.md?plain=1#L135) |
| [`events_of_three_days`](patterns/models/events_of_three_days.sql) | [incremental-microbatch:322](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/build/incremental-microbatch.md?plain=1#L322) |
| [`overwrite_two_days`](patterns/models/overwrite_two_days.sql) | [databricks-incremental-models:124](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/databricks-incremental-models.md?plain=1#L124) |
| [`overwrite_every_day`](patterns/models/overwrite_every_day.sql) | [glue-setup:331](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/glue-setup.md?plain=1#L331), [fabricspark-configs:113](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/fabricspark-configs.md?plain=1#L113), [glue-configs:107](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/glue-configs.md?plain=1#L107), [spark-configs:147](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/spark-configs.md?plain=1#L147) |
| [`last_seen_two_days`](patterns/models/last_seen_two_days.sql) | [databricks-incremental-models:213](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/databricks-incremental-models.md?plain=1#L213) |
| [`last_seen`](patterns/models/last_seen.sql) | [glue-setup:458](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/glue-setup.md?plain=1#L458), [glue-setup:657](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/glue-setup.md?plain=1#L657), [fabricspark-configs:199](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/fabricspark-configs.md?plain=1#L199), [glue-configs:204](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/glue-configs.md?plain=1#L204), [spark-configs:235](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/spark-configs.md?plain=1#L235) |
| [`last_seen_and_today`](patterns/models/last_seen_and_today.sql) | [glue-setup:526](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/glue-setup.md?plain=1#L526) |
| [`users_aggregated`](patterns/models/users_aggregated.sql) | [environment-variables:287](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/environment-variables.md?plain=1#L287) |
| [`overwrite_created_days`](patterns/models/overwrite_created_days.sql) | [bigquery-merge-behavior:201](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/bigquery-merge-behavior.md?plain=1#L201) |
| [`customers_of_today`](patterns/models/customers_of_today.sql) | [glue-setup:919](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/docs/local/connect-data-platform/glue-setup.md?plain=1#L919) |
| [`delete_insert_some_users`](patterns/models/delete_insert_some_users.sql) | [databricks-incremental-models:522](https://github.com/dbt-labs/docs.getdbt.com/blob/37b550199ca357953af155a36b45d88ce263481c/website/docs/reference/resource-configs/databricks-incremental-models.md?plain=1#L522) |

The other 77 were left out:

| | |
| --: | --- |
| 6 | Microbatch |
| 29 | Only a piece: a configuration without a query, or a query with `...` in it |
| 18 | YAML, commands and macros |
| 8 | Python |
| 6 | Placeholders like `<engine-type>` |
| 3 | It reads no table |
| 5 | It needs what only one engine has: a Snowflake stream, MERGE conditions of Databricks, `replace_where`, the replacement of a whole table or of named partitions |
| 2 | It does not run as it is printed |
