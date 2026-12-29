-- same: coalesce written as a case
select order_id, amount - coalesce(discount, 0) as net from {{ source('fizz', 'orders') }}
