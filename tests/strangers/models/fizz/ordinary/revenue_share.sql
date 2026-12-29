-- open: if the orders of a day add up to 0, the share divides by zero
select order_id, order_day, amount / sum(amount) over (partition by order_day) as share
from {{ ref('stg_orders') }}
