-- open: it goes by the key, so a row that changes stays as it was
{{ config(materialized='incremental') }}
select sale_id, amount from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sale_id not in (select sale_id from {{ this }})
{% endif %}
