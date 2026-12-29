select c.country, sum(o.amount) as revenue, sum(b.litres) as litres
from {{ ref('orders') }} o
join {{ source('raw', 'barrels') }} b on b.order_id = o.order_id
join {{ source('raw', 'customers') }} c on c.customer_id = o.customer_id
where o.status <> 'cancelled'
group by c.country
