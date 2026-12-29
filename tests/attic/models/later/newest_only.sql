-- wrong: a later run reads only the newest sale
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at = (select max(sold_at) from {{ source('raw', 'sales') }})
{% endif %}
