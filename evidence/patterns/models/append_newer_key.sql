{{ config(incremental_strategy='append') }}
select * from {{ source('raw', 'orders') }}
{% if is_incremental() %}
    where order_id > (select max(order_id) from {{ this }})
{% endif %}
