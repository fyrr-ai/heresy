-- open: a station without a rental is not here, and the relationships test on pedal.stations, which points to this model, fails. One station and no rental
select station_id, count(*) as rentals
from {{ source('pedal', 'rentals') }}
group by station_id
