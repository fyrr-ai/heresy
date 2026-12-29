-- fine: rank() gives stations with the same revenue the same place
select station_id, sum(fee) as revenue, rank() over (order by sum(fee) desc) as place
from {{ source('pedal', 'rentals') }}
where status = 'done'
group by station_id
