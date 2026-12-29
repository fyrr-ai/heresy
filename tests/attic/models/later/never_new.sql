-- not checked: it is never rebuilt, so nobody can say what it should be
{{ config(full_refresh=false) }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select max(sold_at) from {{ this }})
{% endif %}
