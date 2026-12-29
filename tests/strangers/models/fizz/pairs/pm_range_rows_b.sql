-- differ: two orders of a customer at the same moment. _a gives both the total of both
select order_id, sum(amount) over (partition by customer_id order by ordered_at, order_id) as so_far from {{ source('fizz', 'orders') }}
