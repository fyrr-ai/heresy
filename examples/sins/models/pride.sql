-- was right the first time, so it never looks at a row again. There is an `updated_at`, but who asks?
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select coalesce(max(sold_at), '1900-01-01') - interval 3 day from {{ this }})
{% endif %}
