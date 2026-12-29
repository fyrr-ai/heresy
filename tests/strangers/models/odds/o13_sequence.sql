-- wrong: a later batch restarts numbering at one.
{{ config(materialized='incremental', unique_key='id') }}
select id, row_number() over(order by ts,id) as pos, ts from {{ source('odds', 'fresh') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
