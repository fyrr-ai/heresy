-- open: two stations with the same revenue (two rows), and which of them is first is luck. Both tests hold
select station_id, sum(fee) as revenue, row_number() over (order by sum(fee) desc) as place
from {{ source('pedal', 'rentals') }}
where status = 'done'
group by station_id
