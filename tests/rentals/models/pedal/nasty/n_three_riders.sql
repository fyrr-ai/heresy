-- open: a station with three riders whose rentals are all still open has no fee to add up, and not_null fails. Three rows
select station_id, count(distinct rider_id) as riders, sum(fee) / count(distinct rider_id) as fee_per_rider
from {{ source('pedal', 'rentals') }}
group by station_id
having count(distinct rider_id) >= 3
