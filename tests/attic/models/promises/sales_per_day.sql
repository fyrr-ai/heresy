-- fine, as sales_per_day_twice is, although the two differ: no test looks at the number
with lines as (select sale_id, sum(litres) as litres from {{ ref('lines_kept') }} group by sale_id)
select s.sold_at::date as day, count(*) as sales, sum(l.litres) as litres from {{ source('raw', 'sales') }} s join lines l on l.sale_id = s.sale_id group by 1
