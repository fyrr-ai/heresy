-- differ: a customer with exactly three orders
select customer_id, count(*) as orders from {{ source('fizz', 'orders') }} group by 1 having count(*) >= 3
