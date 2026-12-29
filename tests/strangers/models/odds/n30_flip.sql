-- fine: correct. Rebuilding the whole affected key including a stale dimension requires no watermark.
{{ config(materialized='incremental',unique_key='id') }}
select s.id,coalesce(p.region,'?') as v from {{ source('odds', 'stream') }} s left join {{ source('odds', 'people') }} p using(cust)
{% if is_incremental() %}where not exists (select 1 from {{ this }} t where s.id=t.id and coalesce(p.region,'?')=t.v){% endif %}
