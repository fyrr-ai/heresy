-- differ: a customer without a paid order has NULL in _a and 0 in _b
select customer_id, sum(amount) filter (where status = 'paid') as paid from {{ source('fizz', 'orders') }} group by 1
