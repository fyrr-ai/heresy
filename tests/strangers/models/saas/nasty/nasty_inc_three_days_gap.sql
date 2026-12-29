-- open: incremental merge filtering >= max(source) - 1 day survives 1 and 2 newer days between runs, but permanently loses day 2 when 3 newer days arrive between two runs
{{ config(materialized='incremental', unique_key='event_id', incremental_strategy='merge') }}
select
    event_id,
    account_id,
    occurred_at::date as event_date,
    units
from {{ ref('stg_usage_events') }}
{% if is_incremental() %}
where occurred_at::date >= (
    select max(occurred_at::date) - interval '1 day'
    from {{ ref('stg_usage_events') }}
)
{% endif %}
