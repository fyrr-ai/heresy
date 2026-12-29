-- fine: the order is total, because rental_id is unique
select rider_id, first(station_id order by started_at, rental_id) as first_station, min(started_at) as first_rental
from {{ source('pedal', 'rentals') }}
where rider_id is not null
group by rider_id
