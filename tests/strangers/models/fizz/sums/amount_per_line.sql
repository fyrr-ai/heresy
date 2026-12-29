-- fine: each row is one line of an order, and the sum of one amount is that amount
select o.order_id, l.line_no, sum(o.amount) as order_amount, sum(l.qty) as bottles
from {{ ref('stg_orders') }} o
join {{ source('fizz', 'lines') }} l using (order_id)
group by 1, 2
