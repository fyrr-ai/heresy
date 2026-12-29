-- differ: a station with a done rental and another one. _b divides by both. Two rows
select station_id, avg(fee) filter (where status = 'done') as avg_fee from {{ source('pedal', 'rentals') }} group by station_id
