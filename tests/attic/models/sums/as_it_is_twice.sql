-- open: the same with a row for each delivery of the sale
select l.goo, sum(l.litres * coalesce(s.quantity, 1)) as litres
from {{ source('raw', 'lines') }} l
left join {{ source('raw', 'sales') }} s using (sale_id)
left join {{ source('raw', 'deliveries') }} d using (sale_id)
group by 1
