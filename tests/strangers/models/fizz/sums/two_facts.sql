-- fine: payments and refunds are each added up before they meet the order
with paid as (select order_id, sum(amount) as paid from {{ source('fizz', 'payments') }} group by 1),
     back as (select order_id, sum(amount) as refunded from {{ source('fizz', 'refunds') }} group by 1)
select o.customer_id, sum(o.amount) as ordered, sum(p.paid) as paid, sum(b.refunded) as refunded
from {{ ref('stg_orders') }} o
left join paid p using (order_id)
left join back b using (order_id)
group by 1
