-- fine: correct. One row per immutable id, all rows reloaded.
{{ config(materialized='incremental', unique_key='id', incremental_strategy='merge') }}
select id,ts,amount from {{ source('odds', 'stream') }}
