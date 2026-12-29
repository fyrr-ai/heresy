-- never forgives an empty first day: the latest of no rows is NULL, and nothing is later than NULL
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select max(sold_at) from {{ this }})
{% endif %}
