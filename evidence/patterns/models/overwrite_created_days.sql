{{ config(incremental_strategy='delete+insert', unique_key='created_date') }}
select
  user_id,
  event_type,
  event_ts,
  -- values of this column must match the data type + granularity defined above
  date_trunc('day', event_ts) as created_date

from {{ source('raw', 'events') }}
