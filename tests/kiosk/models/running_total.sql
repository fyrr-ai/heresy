{{ config(unique_key='sale_id') }}
select sale_id, sold_at, sum(amount) over (order by sold_at, sale_id) as total from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
