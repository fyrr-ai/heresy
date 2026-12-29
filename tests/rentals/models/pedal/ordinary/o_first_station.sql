-- open: first() without an order takes the row that was read first. Two rentals of a rider at two stations are enough, no tie is needed
select rider_id, first(station_id) as first_station, min(started_at) as first_rental
from {{ source('pedal', 'rentals') }}
where rider_id is not null
group by rider_id
