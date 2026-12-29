{{ config(unique_key='order_id') }}
select order_id, amount from {{ source('raw', 'orders') }}
{% if is_incremental() %}
where order_id > (select max(order_id) from {{ this }})
{% endif %}
