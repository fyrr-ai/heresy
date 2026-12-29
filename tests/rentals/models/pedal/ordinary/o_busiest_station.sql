-- open: two stations with the same number of rentals (two rows), and which of them comes out is luck. The tie is between groups, not between rows
select station_id, count(*) as rentals
from {{ source('pedal', 'rentals') }}
group by station_id
order by rentals desc
limit 1
