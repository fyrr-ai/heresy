-- open: the same without a sort, so the text depends on the order of the rows as soon as an order has two products
select l.order_id, string_agg(p.name, ', ') as products
from {{ source('fizz', 'lines') }} l
left join {{ source('fizz', 'products') }} p using (product_id)
group by 1
