-- wrong: the filter for the quantity is there in later runs only
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where quantity > 0 and sold_at >= (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
