-- open: a row may be late, but only by half an hour
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select max(sold_at) - interval 30 minute from {{ this }})
{% endif %}
