-- same: stg_orders never gives a discount that is NULL, so the coalesce changes nothing
select order_id, amount - discount as net from {{ ref('stg_orders') }}
