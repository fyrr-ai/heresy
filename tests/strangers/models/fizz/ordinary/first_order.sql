-- open: two orders of a customer at the same moment are both the first one, and unique fails
with first as (select customer_id, min(ordered_at) as first_at from {{ ref('stg_orders') }} group by 1)
select o.customer_id, o.order_id as first_order_id, o.ordered_at as first_at, o.amount
from {{ ref('stg_orders') }} o
join first f on f.customer_id = o.customer_id and f.first_at = o.ordered_at
