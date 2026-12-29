-- open: a row may be late, but by less than two hours
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select max(sold_at) - interval 2 hour from {{ this }})
{% endif %}
