-- fine: the products of an order as a sorted list and as a text. The order of the rows does not matter, because both are sorted
select l.order_id, list(distinct p.name order by p.name) as products, string_agg(distinct p.category, ', ' order by p.category) as categories, count(*) as lines
from {{ source('fizz', 'lines') }} l
left join {{ source('fizz', 'products') }} p using (product_id)
group by 1
