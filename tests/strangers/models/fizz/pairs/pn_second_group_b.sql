-- differ: it takes two customers of the same country with an order each
select o.order_id, count(*) over (partition by c.country) as n from {{ source('fizz', 'orders') }} o join {{ source('fizz', 'customers') }} c on c.customer_id = o.customer_id
