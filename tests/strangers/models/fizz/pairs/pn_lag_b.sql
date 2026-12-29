-- same: the order before, with lag and with a subquery. order_id is unique
select o.order_id, (select o2.amount from {{ source('fizz', 'orders') }} o2 where o2.customer_id = o.customer_id and o2.order_id < o.order_id order by o2.order_id desc limit 1) as before from {{ source('fizz', 'orders') }} o
