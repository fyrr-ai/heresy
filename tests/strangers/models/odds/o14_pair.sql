-- open: original prediction omitted invoice changes. A move of the same line to a different invoice leaves a stale row.
{{ config(materialized='incremental', unique_key=['invoice', 'line_id'], incremental_strategy='merge') }}
select * from {{ source('odds', 'lines') }}
