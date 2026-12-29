{{ config(unique_key='order_id', incremental_strategy='merge') }}
select * from {{ source('raw', 'orders') }}
{% if is_incremental() %}
where
  updated_at > (select max(updated_at) from {{ this }})
{% endif %}
