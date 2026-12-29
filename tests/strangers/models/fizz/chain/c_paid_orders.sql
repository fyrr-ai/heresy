-- fine: it stays the same behind the change, because it took the paid orders only
select order_id, amount from {{ ref('c_orders') }} where status = 'paid'
