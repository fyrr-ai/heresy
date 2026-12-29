-- open: an order without a refund has no net amount, because the sum of nothing is NULL. Most orders have no refund, so not_null fails on any ordinary day
select o.order_id, o.amount - sum(r.amount) as net
from {{ ref('stg_orders') }} o
left join {{ source('fizz', 'refunds') }} r using (order_id)
group by o.order_id, o.amount
