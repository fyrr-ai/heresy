-- differ: from 23:00 to 01:00 is less than 24 hours and not the same day. One row
select rental_id, date_diff('hour', started_at, ended_at) < 24 as same_day from {{ source('pedal', 'rentals') }}
