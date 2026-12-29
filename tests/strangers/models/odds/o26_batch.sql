-- open: even strictly new arrivals can be lost when more than two arrive between runs.
{{ config(materialized='incremental', unique_key='id') }}
select id, amount, ts from {{ source('odds', 'fresh') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}) order by ts desc,id desc limit 2{% endif %}
