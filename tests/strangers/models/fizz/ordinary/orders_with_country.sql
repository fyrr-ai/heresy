-- open: an order whose customer is not in raw.customers has no country, and nothing promises that every order has a customer
select o.order_id, c.country
from {{ ref('stg_orders') }} o
left join {{ source('fizz', 'customers') }} c using (customer_id)
