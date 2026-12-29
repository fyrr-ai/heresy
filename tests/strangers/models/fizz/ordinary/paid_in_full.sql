-- open: an order with two payments is there twice, and unique fails. Neither payment alone covers the amount, so it also says false although the order is paid
select o.order_id, p.amount >= o.amount as paid_in_full
from {{ ref('stg_orders') }} o
join {{ source('fizz', 'payments') }} p using (order_id)
