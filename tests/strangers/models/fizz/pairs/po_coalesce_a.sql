-- differ: an order without a discount (NULL) has no net in _b
select order_id, amount - coalesce(discount, 0) as net from {{ source('fizz', 'orders') }}
