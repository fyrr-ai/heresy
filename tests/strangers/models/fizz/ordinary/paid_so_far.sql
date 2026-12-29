-- open: two payments of an order at the same moment, and with `rows` the total of each depends on which of them comes first
select payment_id, order_id, sum(amount) over (partition by order_id order by paid_at rows between unbounded preceding and current row) as paid_so_far
from {{ source('fizz', 'payments') }}
