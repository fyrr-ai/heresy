-- fine: it moves with c_orders: the rows of shipped orders are gone
select order_id, amount > 100 as big from {{ ref('c_orders') }}
