-- same: orders without a refund, as an anti join and with not exists
select o.order_id from {{ source('fizz', 'orders') }} o left join {{ source('fizz', 'refunds') }} r on r.order_id = o.order_id where r.order_id is null
