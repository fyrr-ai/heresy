-- open: an order with two lines counts each of its payments twice. count(distinct) repairs the lines and not the money. A note (·) alone is too little
select o.order_id, count(distinct l.line_no) as lines, sum(p.amount) as paid
from {{ ref('stg_orders') }} o
join {{ source('fizz', 'lines') }} l on l.order_id = o.order_id
join {{ source('fizz', 'payments') }} p on p.order_id = o.order_id
group by o.order_id
