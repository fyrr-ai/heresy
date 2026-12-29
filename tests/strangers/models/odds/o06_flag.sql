-- fine: correct except for physical deletion. All rows including tombstones are merged.
{{ config(materialized='incremental', unique_key='id', incremental_strategy='merge') }}
select * from {{ source('odds', 'sales') }}
