-- wrong: incremental daily sum uses occurred_at > max(last_event_at) without coalesce; overwrites partial days (Greed), empty first day stays empty (Wrath), loses same/late events
{{ config(materialized='incremental', unique_key=['account_id', 'usage_date']) }}
select
    account_id,
    occurred_at::date as usage_date,
    sum(units) as total_units,
    max(occurred_at) as last_event_at
from {{ ref('stg_usage_events') }}
{% if is_incremental() %}
where occurred_at > (select max(last_event_at) from {{ this }})
{% endif %}
group by account_id, occurred_at::date
