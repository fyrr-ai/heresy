-- fine: it moves with c_orders, two models away: a smaller revenue, and a country whose orders are all shipped is gone
select c.country, sum(t.amount) as revenue
from {{ ref('c_customer_orders') }} t
join {{ source('fizz', 'customers') }} c using (customer_id)
group by 1
