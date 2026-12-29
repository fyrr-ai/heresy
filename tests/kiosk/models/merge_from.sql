{{ config(unique_key='sale_id', incremental_strategy='merge') }}
select sale_id, amount, updated_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where updated_at >= (select coalesce(max(updated_at), '1900-01-01') from {{ this }})
{% endif %}
