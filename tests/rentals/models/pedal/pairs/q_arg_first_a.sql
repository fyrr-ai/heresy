-- same wherever the result is certain. Two rentals of a rider at the same moment at two stations make both a matter of luck, and a difference without that word would be a false alarm
select rider_id, first(station_id order by started_at) as first_station from {{ source('pedal', 'rentals') }} group by rider_id
