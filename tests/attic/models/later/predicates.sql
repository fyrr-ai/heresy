-- not checked: the config has something that is not supported yet
{{ config(unique_key='sale_id', incremental_strategy='merge', incremental_predicates=["DBT_INTERNAL_DEST.sold_at > '2026-01-01'"]) }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
