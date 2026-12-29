-- same: a window against a join with the grouped table. customer_id is never NULL
select order_id, amount, max(amount) over (partition by customer_id) as top from {{ source('fizz', 'orders') }}
