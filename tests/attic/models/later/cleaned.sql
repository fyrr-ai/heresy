-- not checked: a hook deletes rows
{{ config(unique_key='sale_id', post_hook='delete from {{ this }} where amount = 0') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
