-- wrong: a stale load date corrupts amount on the third daily run. The second run retains the old date.
{{ config(materialized='incremental', unique_key='id') }}
select id, {% if is_incremental() %}case when (select max(loaded_at) from {{ this }}) < current_date - 1 then 0 else amount end{% else %}amount{% endif %} as amount, {% if is_incremental() %}(select max(loaded_at) from {{ this }}){% else %}current_date{% endif %} as loaded_at from {{ source('odds', 'audit') }}
