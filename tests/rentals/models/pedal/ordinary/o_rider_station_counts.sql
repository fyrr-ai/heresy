-- fine: rentals without a rider are one group for each station
select rider_id, station_id, count(*) as rentals
from {{ source('pedal', 'rentals') }}
group by rider_id, station_id
