-- fine: the payments are added up before the join, so an order with two payments is there once and paid is their sum
with paid as (
    select order_id, sum(amount) as paid, count(*) as payments from {{ source('fizz', 'payments') }} group by order_id
)
select o.order_id, o.amount, coalesce(p.paid, 0) as paid, o.amount - coalesce(p.paid, 0) as due
from {{ ref('stg_orders') }} o
left join paid p using (order_id)
