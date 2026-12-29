-- open: a day on which every rental is still open has no revenue, and not_null fails. The test on pedal.rentals.fee holds only where status = 'done', so it does not save this
select started_at::date as day, count(*) as rentals, count(ended_at) as finished, sum(fee) as revenue
from {{ source('pedal', 'rentals') }}
where status <> 'cancelled'
group by 1
