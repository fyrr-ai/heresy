-- differ: an order with a negative amount (a correction), which gets a positive net in _b only if the discount is larger; _a takes the size of the amount first
select order_id, abs(amount) - coalesce(discount, 0) as net from {{ source('fizz', 'orders') }}
