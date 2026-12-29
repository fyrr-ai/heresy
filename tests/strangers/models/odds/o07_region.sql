-- open: a dimension arriving or changing after the fact does not update old rows.
{{ config(materialized='incremental', unique_key='id') }}
select s.id,s.ts,p.region from {{ source('odds', 'stream') }} s left join {{ source('odds', 'people') }} p using(cust)
{% if is_incremental() %}where s.ts > (select coalesce(max(ts), timestamp '-infinity') from {{ this }}){% endif %}
