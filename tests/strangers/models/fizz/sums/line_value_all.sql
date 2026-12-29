-- open: raw.prices has one current price for each product (a test says so), and old ones beside it. This join takes all of them, so a line counts once for each price that its product ever had
select l.order_id, sum(l.qty) as bottles, sum(l.qty * pr.price) as value
from {{ source('fizz', 'lines') }} l
join {{ source('fizz', 'prices') }} pr on pr.product_id = l.product_id
group by 1
