-- fine: every run rebuilds it, so there are no later runs
{{ config(full_refresh=true) }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select max(sold_at) from {{ this }})
{% endif %}
