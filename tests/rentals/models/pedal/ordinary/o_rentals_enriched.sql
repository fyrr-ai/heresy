-- open: station_city is NULL if the station of a rental is not in pedal.stations (station_id has no relationships test), or if that station has no city. It takes both promises
select r.rental_id, r.fee, ri.city as rider_city, s.city as station_city, b.kind
from {{ source('pedal', 'rentals') }} r
left join {{ source('pedal', 'riders') }} ri on ri.rider_id = r.rider_id
left join {{ source('pedal', 'stations') }} s on s.station_id = r.station_id
left join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
