-- fine: it moves with c_orders: a customer with shipped orders only is gone, the others have fewer orders and a smaller amount
select customer_id, count(*) as orders, sum(amount) as amount from {{ ref('c_orders') }} group by 1
