-- fine: these are sales without a delivery. A delivery that is not there cannot be counted twice.
select s.customer_id, sum(case when d.sale_id is null then 1 else 0 end) as open_sales, sum(coalesce(d.litres, 5)) as litres
from {{ source('raw', 'sales') }} s
left join (select sale_id, sum(litres) as litres from {{ source('raw', 'deliveries') }} group by 1) d using (sale_id)
group by 1
