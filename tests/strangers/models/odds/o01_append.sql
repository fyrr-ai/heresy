-- wrong: wrong on idle. Append rereads the high water mark.
{{ config(materialized='incremental') }}
select id, amount, ts from {{ source('odds', 'stream') }}
{% if is_incremental() %}where ts >= (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
