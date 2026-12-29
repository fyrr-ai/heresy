-- differ: a station with two different fees. lowest and highest have changed places
select station_id, max(fee) as lowest, min(fee) as highest from {{ source('pedal', 'rentals') }} group by station_id
