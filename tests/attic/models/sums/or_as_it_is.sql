-- fine: a line whose sale is not there counts as it is, and still only once
select l.goo, sum(l.litres * coalesce(s.quantity, 1)) as litres
from {{ source('raw', 'lines') }} l left join {{ source('raw', 'sales') }} s using (sale_id)
group by 1
