-- open: a customer with two plans is there twice, and unique fails. A customer with orders only is there once
select coalesce(p.customer_id, o.customer_id) as customer_id, p.plan, o.orders
from {{ source('fizz', 'plans') }} p
full join (select customer_id, count(*) as orders from {{ source('fizz', 'orders') }} group by 1) o using (customer_id)
