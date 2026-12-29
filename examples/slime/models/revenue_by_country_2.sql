-- the same request, written by somebody who has not seen the other one
with volume as (select order_id, sum(litres) as litres from {{ source('raw', 'barrels') }} group by order_id)
select c.country, sum(o.amount) as revenue, sum(v.litres) as litres
from {{ ref('orders') }} o
join volume v on v.order_id = o.order_id
join {{ source('raw', 'customers') }} c on c.customer_id = o.customer_id
where o.status <> 'cancelled'
group by c.country
