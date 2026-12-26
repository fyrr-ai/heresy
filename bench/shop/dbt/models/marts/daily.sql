with volume as (select order_id, sum(litres) as litres from {{ ref('stg_barrels') }} group by order_id)
select o.day, o.country,
       count(*) as orders,
       coalesce(sum(o.eur), 0) as revenue,
       count(*) filter (where o.eur is null) as waiting,
       sum(v.litres) as litres
from {{ ref('int_orders') }} o
join volume v on v.order_id = o.order_id
group by o.day, o.country
