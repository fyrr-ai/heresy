-- differ: a customer whose first order has no discount and a later one has
select order_id, first_value(discount ignore nulls) over (partition by customer_id order by order_id rows between unbounded preceding and unbounded following) as first_discount from {{ source('fizz', 'orders') }}
