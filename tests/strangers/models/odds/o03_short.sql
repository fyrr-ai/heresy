-- open: a row exactly three days late is lost.
{{ config(materialized='incremental', unique_key='id') }}
select id, amount, ts from {{ source('odds', 'recent') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}) - interval '3 days'{% endif %}
