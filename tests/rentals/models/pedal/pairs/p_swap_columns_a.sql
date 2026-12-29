-- differ: a station with two different fees. lowest and highest have changed places
select station_id, min(fee) as lowest, max(fee) as highest from {{ source('pedal', 'rentals') }} group by station_id
