-- fine: it moves with c_orders: another customer can be at the top, if the one before had shipped orders
select customer_id, amount from {{ ref('c_customer_orders') }} order by amount desc, customer_id limit 1
