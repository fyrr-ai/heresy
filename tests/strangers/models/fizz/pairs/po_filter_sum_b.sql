-- differ: a customer without a paid order has NULL in _a and 0 in _b
select customer_id, sum(case when status = 'paid' then amount else 0 end) as paid from {{ source('fizz', 'orders') }} group by 1
