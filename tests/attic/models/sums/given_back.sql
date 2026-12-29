-- open: what is less than nothing can be there twice as well
select s.customer_id, sum(-s.amount) as given_back
from {{ source('raw', 'sales') }} s join {{ source('raw', 'lines') }} l using (sale_id)
group by 1
