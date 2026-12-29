-- wrong: later filter on a second CTE forgets refunds even with a strictly newer timestamp.
{{ config(materialized='incremental', unique_key='id') }}
with delta as (select * from {{ source('odds', 'fresh') }} {% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}),
clean as (select * from delta {% if is_incremental() %}where amount >= 0{% endif %})
select * from clean
