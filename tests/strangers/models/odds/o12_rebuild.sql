-- fine: correct. Whole affected days are recomputed including late arrivals.
{{ config(materialized='incremental', unique_key='dt') }}
with changed as (select distinct ts::date as dt from {{ source('odds', 'stream') }}
{% if is_incremental() %}where id not in (select unnest(ids) from {{ this }}){% endif %})
select ts::date as dt,sum(amount) total,list(id order by id) ids from {{ source('odds', 'stream') }}
{% if is_incremental() %}where ts::date in (select dt from changed){% endif %} group by 1
