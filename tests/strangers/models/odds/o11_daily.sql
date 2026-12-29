-- wrong: partial days overwrite prior sales, even for strictly newer arrivals.
{{ config(materialized='incremental', unique_key='dt') }}
select ts::date as dt, sum(amount) total,max(ts) ts from {{ source('odds', 'fresh') }}
{% if is_incremental() %}where ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
group by 1
