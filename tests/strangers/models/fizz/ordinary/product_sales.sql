-- fine: a line looks up its product. Bottles and sales count each line once, and the litres of a product are multiplied by the bottles of the line
select p.category, sum(l.qty) as bottles, sum(l.qty * l.unit_price) as sales, sum(l.qty * p.litres) as litres
from {{ source('fizz', 'lines') }} l
join {{ source('fizz', 'products') }} p using (product_id)
group by 1
