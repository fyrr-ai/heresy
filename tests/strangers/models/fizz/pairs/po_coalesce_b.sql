-- differ: an order without a discount (NULL) has no net in _b
select order_id, amount - discount as net from {{ source('fizz', 'orders') }}
