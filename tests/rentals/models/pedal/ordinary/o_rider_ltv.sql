-- fine: a window and distinct instead of group by. The rentals without a rider are one row, and unique does not look at NULL
select distinct rider_id, sum(fee) over (partition by rider_id) as ltv, count(*) over (partition by rider_id) as rentals
from {{ source('pedal', 'rentals') }}
where status = 'done'
