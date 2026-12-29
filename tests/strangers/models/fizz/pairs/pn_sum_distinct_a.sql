-- differ: an order with two payments of the same amount. _b counts it once
select o.order_id, p.paid from {{ source('fizz', 'orders') }} o left join (select order_id, sum(amount) as paid from {{ source('fizz', 'payments') }} group by 1) p on p.order_id = o.order_id
