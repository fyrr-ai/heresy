-- differ: a customer without orders has 0 orders in customer_value_right, so _a divides 0 by 0
select customer_id, value / nullif(orders, 0) as average from {{ ref('customer_value_right') }}
