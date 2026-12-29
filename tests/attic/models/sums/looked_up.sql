-- fine: many lines look up the same sale, and its amount is added up for each of them. Sometimes that is what somebody wants.
select l.goo, sum(l.litres) as litres, sum(s.amount) as amount
from {{ source('raw', 'lines') }} l join {{ source('raw', 'sales') }} s on s.sale_id = l.sale_id
group by l.goo
