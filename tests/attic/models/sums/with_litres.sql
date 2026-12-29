-- open: the amount of a sale counts once for each of its lines
select s.customer_id, sum(s.amount) as revenue, sum(l.litres) as litres
from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l on l.sale_id = s.sale_id
group by s.customer_id
