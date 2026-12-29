-- same: at exactly 100 both give 0, and below and above as well
select order_id, greatest(0, amount - 100) * 0.1 as bonus from {{ source('fizz', 'orders') }}
