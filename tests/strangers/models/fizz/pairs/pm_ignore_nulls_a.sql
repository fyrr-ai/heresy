-- differ: a customer whose first order has no discount and a later one has
select order_id, first_value(discount) over (partition by customer_id order by order_id) as first_discount from {{ source('fizz', 'orders') }}
