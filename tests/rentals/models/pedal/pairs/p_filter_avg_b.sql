-- differ: a station with a done rental and another one. _b divides by both. Two rows
select station_id, avg(case when status = 'done' then fee else 0 end) as avg_fee from {{ source('pedal', 'rentals') }} group by station_id
