-- open: litres times amount are there once for each line, but there can be several deliveries
select l.goo, sum(l.litres * s.amount) as worth
from {{ source('raw', 'lines') }} l
join {{ source('raw', 'sales') }} s using (sale_id)
left join {{ source('raw', 'deliveries') }} d using (sale_id)
group by 1
