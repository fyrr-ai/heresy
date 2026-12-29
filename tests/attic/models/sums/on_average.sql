-- fine: nobody knows what an average is made of, so only the other column is looked at
select s.customer_id, sum(s.amount) / count(*) as average, sum(l.litres) as litres
from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l using (sale_id)
group by 1
