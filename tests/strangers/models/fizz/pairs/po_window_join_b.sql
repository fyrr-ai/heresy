-- same: a window against a join with the grouped table. customer_id is never NULL
select o.order_id, o.amount, t.top from {{ source('fizz', 'orders') }} o join (select customer_id, max(amount) as top from {{ source('fizz', 'orders') }} group by 1) t on t.customer_id = o.customer_id
