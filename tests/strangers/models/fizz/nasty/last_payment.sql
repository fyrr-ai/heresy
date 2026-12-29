-- fine: the last payment of each order, picked after the join. payment_id breaks every tie, so the order of the rows does not matter and unique holds
select o.order_id, p.method, p.amount as last_amount
from {{ ref('stg_orders') }} o
join {{ source('fizz', 'payments') }} p using (order_id)
qualify row_number() over (partition by o.order_id order by p.paid_at desc, p.payment_id desc) = 1
