{{ config(incremental_strategy='append') }}
select * from {{ source('raw', 'orders') }}
{% if is_incremental() %}
   where order_date > (select max(order_date) from {{ this }})
{% endif %}
