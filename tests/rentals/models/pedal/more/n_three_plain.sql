-- open: a station with three rentals that are all still open has no fee to add up, and not_null fails. Three rows of one table
select station_id, sum(fee) / count(*) as avg_fee
from {{ source('pedal', 'rentals') }}
group by station_id
having count(*) >= 3
