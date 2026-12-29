-- same: qualify against a subquery with rn = 1. payment_id breaks every tie
select order_id, method, paid_at from (select *, row_number() over (partition by order_id order by paid_at desc, payment_id desc) as rn from {{ source('fizz', 'payments') }}) where rn = 1
