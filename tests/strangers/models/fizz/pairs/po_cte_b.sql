-- same: a subquery became a CTE
with paid as (select order_id, sum(amount) as paid from {{ source('fizz', 'payments') }} group by order_id), o as (select * from {{ source('fizz', 'orders') }}) select o.order_id, o.amount - coalesce(paid.paid, 0) as due from o left join paid using (order_id)
