-- open: incremental merge taking top 2 distinct event_dates via dense_rank survives 1 and 2 newer days between runs, but loses day 2 when 3 newer days arrive between two runs
{{ config(materialized='incremental', unique_key='event_id', incremental_strategy='merge') }}
with base as (
    select
        event_id,
        account_id,
        occurred_at::date as event_date,
        units,
        dense_rank() over (order by occurred_at::date desc) as day_rk
    from {{ ref('stg_usage_events') }}
)
select event_id, account_id, event_date, units
from base
{% if is_incremental() %}
where day_rk <= 2
{% endif %}
