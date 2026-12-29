-- does not look back for those who come late
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
