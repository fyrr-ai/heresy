-- differ: a customer with one order with a discount and one without (NULL): _a divides by one, _b by two
select customer_id, sum(discount) / count(*) as discount from {{ source('fizz', 'orders') }} group by 1
