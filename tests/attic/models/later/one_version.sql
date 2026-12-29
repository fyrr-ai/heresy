-- open: a change that is late never gets in. The model keeps the newest change of each order.
{{ config(unique_key='order_id') }}
select order_id, qty, updated_at from {{ source('raw', 'changes') }}
{% if is_incremental() %}
where updated_at >= (select coalesce(max(updated_at), '1900-01-01') from {{ this }})
{% endif %}
qualify row_number() over (partition by order_id order by updated_at desc) = 1
