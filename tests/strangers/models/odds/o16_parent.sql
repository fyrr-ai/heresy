-- open: a strict cursor loses ties and late arrivals.
{{ config(materialized='incremental', unique_key='id') }}
select id, amount, ts from {{ source('odds', 'stream') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
