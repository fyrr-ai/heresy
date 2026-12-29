-- fine: with a note: a line looks up the price of its product, and many lines look up the same one
select l.order_id, sum(p.price) as list_price
from {{ source('fizz', 'lines') }} l
join {{ source('fizz', 'products') }} p using (product_id)
group by 1
