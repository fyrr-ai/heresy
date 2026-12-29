-- open: an order with two refunds counts each payment twice, and one with two payments each refund twice. Both sums are inside one column
select o.order_id, coalesce(sum(p.amount), 0) - coalesce(sum(r.amount), 0) as balance
from {{ ref('stg_orders') }} o
left join {{ source('fizz', 'payments') }} p on p.order_id = o.order_id
left join {{ source('fizz', 'refunds') }} r on r.order_id = o.order_id
group by o.order_id
