-- wrong: incremental append with >= and no unique_key re-appends the newest rows when nothing happens (Gluttony)
{{ config(materialized='incremental', incremental_strategy='append') }}
select
    account_id,
    occurred_at::date as activity_date,
    max(occurred_at) as last_event_at
from {{ ref('stg_usage_events') }}
{% if is_incremental() %}
where occurred_at >= (select coalesce(max(last_event_at), timestamp '1970-01-01') from {{ this }})
{% endif %}
group by account_id, occurred_at::date
