-- wrong: correct for one new arrival but two together lose a row.
{{ config(materialized='incremental', unique_key='id') }}
select id, amount, ts from {{ source('odds', 'fresh') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}) order by ts desc,id desc limit 1{% endif %}
