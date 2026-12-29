-- open: the filter on the orders turns the left join into an inner one. A customer without an order, or with cancelled orders only, is gone, and every_customer_has_a_value fails
select c.customer_id, c.country, count(o.order_id) as orders, coalesce(sum(o.amount), 0) as value
from {{ source('fizz', 'customers') }} c
left join {{ ref('stg_orders') }} o on o.customer_id = c.customer_id
where o.status <> 'cancelled'
group by 1, 2
