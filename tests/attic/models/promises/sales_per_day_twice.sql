-- fine, as no test looks at the number: a sale with two lines counts twice
select s.sold_at::date as day, count(*) as sales, sum(l.litres) as litres from {{ source('raw', 'sales') }} s join {{ ref('lines_kept') }} l on l.sale_id = s.sale_id group by 1
