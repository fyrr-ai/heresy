-- open: two changes of one order, and the merge writes the newest over both
{{ config(unique_key='order_id', incremental_strategy='merge') }}
select order_id, qty, updated_at from {{ source('raw', 'changes') }}
{% if is_incremental() %}
where updated_at >= (select coalesce(max(updated_at), '1900-01-01') from {{ this }})
{% endif %}
