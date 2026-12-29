-- differ: an order with two payments is there twice in _b
select o.order_id, o.amount from {{ source('fizz', 'orders') }} o join {{ source('fizz', 'payments') }} p on p.order_id = o.order_id
