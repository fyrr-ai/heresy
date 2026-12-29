-- fine: without `rows` payments of the same moment are taken together, so the order of the rows does not matter
select payment_id, order_id, sum(amount) over (partition by order_id order by paid_at) as paid_so_far
from {{ source('fizz', 'payments') }}
