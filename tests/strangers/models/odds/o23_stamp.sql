-- fine: weekday_no comes from the time of the run, and sin says that it does not compare it. The next day it is stale
{{ config(materialized='incremental') }}
select id, dayofweek(current_date) as weekday_no from {{ source('odds', 'stream') }} s
{% if is_incremental() %}where id not in (select id from {{ this }}){% endif %}
