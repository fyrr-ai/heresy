-- same: at exactly 100 both give 0, and below and above as well
select order_id, case when amount > 100 then (amount - 100) * 0.1 else 0 end as bonus from {{ source('fizz', 'orders') }}
