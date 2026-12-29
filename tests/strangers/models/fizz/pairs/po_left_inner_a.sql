-- differ: an order whose customer is not in raw.customers is missing in _b
select o.order_id, c.country from {{ source('fizz', 'orders') }} o left join {{ source('fizz', 'customers') }} c on c.customer_id = o.customer_id
