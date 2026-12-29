-- same: a subquery became a CTE
select o.order_id, o.amount - coalesce(p.paid, 0) as due from {{ source('fizz', 'orders') }} o left join (select order_id, sum(amount) as paid from {{ source('fizz', 'payments') }} group by order_id) p on p.order_id = o.order_id
