-- open: A NULL item duplicates on an idle run, as can happen even with unique line IDs.
{{ config(materialized='incremental', unique_key=['line_id', 'item']) }}
select * from {{ source('odds', 'lines') }}
