-- open: an average of the order amounts that is weighted by bottles, so the amount has to be there for each line. Open only because bottles can add up to 0
select l.product_id, sum(o.amount * l.qty) / sum(l.qty) as weighted_amount
from {{ source('fizz', 'lines') }} l
join {{ ref('stg_orders') }} o using (order_id)
group by 1
