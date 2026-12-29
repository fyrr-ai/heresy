-- open: a customer with two plans on the day of the order has the order twice, and unique fails. That is no rare thing: a plan that ends on the day on which the next one starts
select o.order_id, p.plan
from {{ ref('stg_orders') }} o
left join {{ source('fizz', 'plans') }} p
  on p.customer_id = o.customer_id and o.order_day between p.started and coalesce(p.ended, date '9999-12-31')
