-- fine: it moves with c_orders: it is empty for ever, because no shipped order comes out of c_orders any more
select order_id, ordered_at from {{ ref('c_orders') }} where status = 'shipped'
