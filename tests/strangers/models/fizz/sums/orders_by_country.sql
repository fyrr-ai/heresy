-- open: count(o.order_id) counts an order once for each of its payments
select c.country, count(o.order_id) as orders
from {{ source('fizz', 'customers') }} c
join {{ ref('stg_orders') }} o on o.customer_id = c.customer_id
join {{ source('fizz', 'payments') }} p on p.order_id = o.order_id
group by 1
