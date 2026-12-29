# ClickHouse (experimental)

Run the same dbt commands you normally use in a **development** database. They connect to ClickHouse and can write tables.
If you already have current artifacts from CI, start at `sin sql`.

```sh
dbt build
dbt docs generate
dbt compile --full-refresh --target-path target/full   # for incremental models
sin sql totals
sin check totals
sin check --strict
```

Heresy reads `metadata.adapter_type` from `target/manifest.json`. It reads the column names and types from
`target/catalog.json` and the full refresh from `target/full/manifest.json`. Keep the artifacts together and compile
both manifests with the same profile and variables. The check runs locally on DuckDB 2.0 or later.
It needs neither a ClickHouse client nor a connection to the warehouse.

## Inspect a query

Here is the [shop's totals model](../tests/shop/models/totals.sql).

```sql
select day, countIf(status = 'paid') as n, sumIf(amount, status = 'paid') as total
from {{ ref('stg_orders') }}
group by day
```

For this model `sin sql totals` prints the following query, reformatted here.

```sql
select day,
       count(*) filter (where status = 'paid') as n,
       coalesce(sum(amount) filter (where status = 'paid'), 0) as total
from "shop"."stg_orders" as stg_orders
group by day
```

The `coalesce` matters. On a day when every order is open, ClickHouse returns zero for this non-nullable amount.
DuckDB's filtered sum would give NULL. The same type information determines which columns can be NULL in generated rows.

Use `sin sql --json` to see the translated columns, SQL and any reason for skipping a model. An incremental model
can have a valid full refresh and a separate `later.not_checked` reason. `sin check --strict` counts skipped checks
and open questions as findings. Inspect a counterexample on ClickHouse before changing a model.

## Later runs

| dbt-clickhouse configuration | What the checker simulates |
| --- | --- |
| `append`, or no key and no strategy | Keep existing rows and insert the new rows |
| `legacy`, or a key with no strategy | Keep rows whose key is absent from the batch, then insert the batch. A NULL single key drops out of the old rows |
| `delete+insert` | Delete matching keys, then insert the batch |
| `insert_overwrite` | Replace the partitions represented in the batch. Requires `partition_by` |
| `ReplacingMergeTree(version)` | Compare the rows after merging within each partition and sorting key. The greatest version wins |

Set the strategy explicitly when the profile uses lightweight deletes. Profile options such as `use_lw_deletes`
do not appear in the manifest. Equal versions can depend on insertion order. The check does not simulate background
merge timing, replicas, shard placement or the interval between a delete and an insert.

## What the artifacts tell us

- **Joins.** `join_use_nulls` in the query or the model's `query_settings` takes precedence. For a profile setting
  Heresy infers the project default from the types of joined columns in the catalog. A tie uses 0. With 0, missing
  non-nullable columns get their type's default, such as 0 or an empty string. With 1, missing values are NULL.
  If a join feeds an expression that hides nullability, set the option explicitly.
- **Sources.** Declare the ClickHouse database as the dbt source's `schema`. If the catalog lacks a source,
  give each column a `data_type`. For `FINAL`, specify the engine and sorting key of the source when dbt has no
  model for it. For example, inside a source table's `config` use the following metadata.

  ```yaml
  meta:
    heresy:
      engine: ReplacingMergeTree(version)
      order_by: [id]
  ```

- **Views.** A refreshable materialized view that replaces its contents is checked as a full query.
  Views triggered by each insert, append-only refreshes and custom materializations can be skipped.
- **Translation limits.** The checker handles a subset of ClickHouse SQL. For example, `cityHash64`, remote table
  functions and microbatch runs have no translation. Settings other than `join_use_nulls` can change results.
  Approximate aggregates, numeric overflow, unusual date strings, time zones, precision beyond microseconds,
  ties and the order of arrays can also give different results. A passing check applies to the translated SQL
  and the generated examples only.

[The integration test](../tests/clickhouse.py) builds a dbt project with dbt-clickhouse and replays generated rows and
later runs with the ClickHouse engine in chDB. [Run it locally](../CONTRIBUTING.md#check-your-change).
