-- differ: from 23:00 to 01:00 is less than 24 hours and not the same day. One row
select rental_id, cast(started_at as date) = cast(ended_at as date) as same_day from {{ source('pedal', 'rentals') }}
