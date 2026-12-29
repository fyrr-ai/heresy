{{ config(incremental_strategy='merge', unique_key='id', merge_update_columns=["names", "salary"]) }}
select * from {{ source('raw', 'staff') }}
