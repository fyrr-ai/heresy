{{ config(unique_key='date_day') }}
select
    date_trunc('day', event_ts) as date_day,
    count(distinct user_id) as daily_active_users

from {{ source('raw', 'events') }}

{% if is_incremental() %}

  -- this filter will only be applied on an incremental run
  -- (uses >= to include records arriving later on the same day as the last run of this model)
  where date_day >= (select coalesce(max(date_day), '1900-01-01') from {{ this }})

{% endif %}

group by 1
