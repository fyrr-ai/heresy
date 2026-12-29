-- fine: the lines are added up before the join
with volume as (select sale_id, sum(litres) as litres from {{ source('raw', 'lines') }} group by 1)
select s.customer_id, sum(s.amount) as revenue, sum(v.litres) as litres, count(*) as sales
from {{ source('raw', 'sales') }} s left join volume v using (sale_id)
group by 1
