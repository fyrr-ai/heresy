-- open: what was ordered and what was delivered stand beside each other, so both can count twice
select c.country, sum(l.litres) as ordered, sum(d.litres) as delivered
from {{ source('raw', 'customers') }} c
left join {{ source('raw', 'sales') }} s using (customer_id)
left join {{ source('raw', 'lines') }} l using (sale_id)
left join {{ source('raw', 'deliveries') }} d using (sale_id)
group by all
