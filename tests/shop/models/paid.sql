select customer, sum(amount) as total from {{ ref('stg_orders') }} where status = 'paid' group by customer
