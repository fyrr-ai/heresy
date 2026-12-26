with volume as (select order_id, sum(litres) as litres from {{ ref('stg_barrels') }} group by order_id)
select date_trunc('month', o.day)::date as month,
       count(*) filter (where o.country <> 'DE') as exports,
       case when count(o.eur) = count(*) then sum(o.eur) / count(*) end as average_order,
       case when count(o.eur) = count(*) then sum(o.eur) / sum(v.litres) end as price
from {{ ref('int_orders') }} o
join volume v on v.order_id = o.order_id
group by 1
