{{ config(unique_key='sale_id') }}
select sale_id, amount, updated_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where updated_at > (select max(updated_at) from {{ this }})
{% endif %}
