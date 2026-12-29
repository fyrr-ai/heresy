-- fine: only the current price is joined, and a test says that each product has one
select l.order_id, sum(l.qty) as bottles, sum(l.qty * pr.price) as value
from {{ source('fizz', 'lines') }} l
join {{ source('fizz', 'prices') }} pr on pr.product_id = l.product_id and pr.is_current
group by 1
