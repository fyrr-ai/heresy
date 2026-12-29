-- fine: the payments are made distinct before the join, so an order with two payments counts once
select o.customer_id, sum(o.amount) as revenue
from {{ ref('stg_orders') }} o
join (select distinct order_id from {{ source('fizz', 'payments') }}) p using (order_id)
group by 1
