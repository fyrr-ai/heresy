-- fine: only renames and casts, and order_id is unique in the source
select order_id, customer_id, amount, coalesce(discount, 0) as discount, status, currency, ordered_at, ordered_at::date as order_day
from {{ source('fizz', 'orders') }}
