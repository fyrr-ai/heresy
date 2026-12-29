-- differ: an order with two payments of the same amount. _b counts it once
select o.order_id, sum(distinct p.amount) as paid from {{ source('fizz', 'orders') }} o left join {{ source('fizz', 'payments') }} p on p.order_id = o.order_id group by o.order_id
