-- open: a deactivated sale stays, even with a newer timestamp.
{{ config(materialized='incremental', unique_key='id', incremental_strategy='merge') }}
select id, ts, amount from {{ source('odds', 'sales') }} where active
{% if is_incremental() %}and ts >= (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
