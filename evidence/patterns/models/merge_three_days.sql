{{ config(unique_key='order_id') }}
select * from {{ source('raw', 'orders') }}
{% if is_incremental() %}
where
  ingested_at > (select max(ingested_at) from {{ this }}) - interval '3 days'
{% endif %}
