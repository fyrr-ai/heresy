-- open: an order with amount 0 divides by zero. Otherwise fine, the refunds are added up before the join
select o.order_id, coalesce(r.refunded, 0) / o.amount as refund_rate
from {{ ref('stg_orders') }} o
left join (select order_id, sum(amount) as refunded from {{ source('fizz', 'refunds') }} group by 1) r using (order_id)
