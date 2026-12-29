{{ config(incremental_strategy='append') }}
select * from {{ source('raw', 'events') }}
{% if is_incremental() %}
  where event_ts >= (select max(event_ts) from {{ this }})
{% endif %}
