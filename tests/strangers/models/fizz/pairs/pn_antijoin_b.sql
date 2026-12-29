-- same: orders without a refund, as an anti join and with not exists
select o.order_id from {{ source('fizz', 'orders') }} o where not exists (select 1 from {{ source('fizz', 'refunds') }} r where r.order_id = o.order_id)
