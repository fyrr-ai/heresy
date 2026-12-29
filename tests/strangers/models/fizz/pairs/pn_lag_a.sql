-- same: the order before, with lag and with a subquery. order_id is unique
select order_id, lag(amount) over (partition by customer_id order by order_id) as before from {{ source('fizz', 'orders') }}
