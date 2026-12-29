-- same: coalesce written as a case
select order_id, amount - case when discount is null then 0 else discount end as net from {{ source('fizz', 'orders') }}
