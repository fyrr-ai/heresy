-- fine: correct. Source is immutable, ids are non-null, and the anti join sees all unseen ids.
{{ config(materialized='incremental') }}
select * from {{ source('odds', 'stream') }} s
{% if is_incremental() %}where not exists (select 1 from {{ this }} t where s.id=t.id){% endif %}
