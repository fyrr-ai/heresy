-- fine: an order without a refund keeps its amount, and the amount of the order is not added up
select o.order_id, o.amount - coalesce(sum(r.amount), 0) as net
from {{ ref('stg_orders') }} o
left join {{ source('fizz', 'refunds') }} r using (order_id)
group by o.order_id, o.amount
