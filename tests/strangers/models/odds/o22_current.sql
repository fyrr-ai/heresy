-- fine: reporting_day is the time of the run, and sin says that it does not compare it. On old sales it is stale the next day
{{ config(materialized='incremental') }}
select id, current_date as reporting_day from {{ source('odds', 'stream') }} s
{% if is_incremental() %}where id not in (select id from {{ this }}){% endif %}
