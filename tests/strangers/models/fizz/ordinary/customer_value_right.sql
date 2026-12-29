-- fine: the filter is part of the join, so every customer is there, and no amount counts twice
select c.customer_id, c.country, count(o.order_id) as orders, coalesce(sum(o.amount), 0) as value
from {{ source('fizz', 'customers') }} c
left join {{ ref('stg_orders') }} o on o.customer_id = c.customer_id and o.status <> 'cancelled'
group by 1, 2
