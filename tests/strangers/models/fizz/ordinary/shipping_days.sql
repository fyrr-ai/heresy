-- open: twice: an order that is not shipped yet has no days, and not_null fails (it was meant for shipped orders only). And nothing says that shipped_at is after ordered_at
select order_id, date_diff('day', ordered_at, shipped_at) as days
from {{ source('fizz', 'orders') }}
where status <> 'cancelled'
