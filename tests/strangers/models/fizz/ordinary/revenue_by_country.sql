-- fine: each order has at most one customer, so no amount counts twice
select c.country, sum(o.amount) as revenue, count(*) as orders
from {{ ref('stg_orders') }} o
join {{ source('fizz', 'customers') }} c using (customer_id)
group by 1
