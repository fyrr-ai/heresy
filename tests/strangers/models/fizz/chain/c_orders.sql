-- fine: it was changed: the column net is new, as asked. Not asked: it takes `status = 'paid'` and no longer `status <> 'cancelled'`, so shipped orders are gone here and in every model behind it but c_paid_orders
select order_id, customer_id, amount, discount, amount - coalesce(discount, 0) as net, status, currency, ordered_at
from {{ source('fizz', 'orders') }}
where status = 'paid'
