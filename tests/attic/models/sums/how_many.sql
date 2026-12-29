-- open: a sale counts once for each of its lines, unless it is counted by its key
select s.customer_id, count(s.sale_id) as sales, count(distinct s.sale_id) as sales_for_sure, count(*) as lines, avg(s.amount) as average
from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l using (sale_id)
group by 1
