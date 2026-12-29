-- open: an order with two lines counts each payment twice, and one with two payments counts each line twice. People do pay twice, so the SQL is wrong
select o.order_id, sum(l.qty * l.unit_price) as goods, sum(p.amount) as paid
from {{ ref('stg_orders') }} o
join {{ source('fizz', 'lines') }} l on l.order_id = o.order_id
join {{ source('fizz', 'payments') }} p on p.order_id = o.order_id
group by o.order_id
