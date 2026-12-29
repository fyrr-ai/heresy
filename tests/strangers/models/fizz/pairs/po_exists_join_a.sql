-- differ: an order with two payments is there twice in _b
select o.order_id, o.amount from {{ source('fizz', 'orders') }} o where exists (select 1 from {{ source('fizz', 'payments') }} p where p.order_id = o.order_id)
