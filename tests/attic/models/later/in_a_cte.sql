-- open: a row must not be late at all. The newest one is looked up in a CTE.
{{ config(unique_key='sale_id') }}
{% if is_incremental() %}
with last as (select max(sold_at) as newest from {{ this }})
{% endif %}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select newest from last)
{% endif %}
