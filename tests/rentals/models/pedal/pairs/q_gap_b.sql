-- differ: two rentals of a rider that start exactly 30 minutes apart. Two rows
select rental_id, started_at - lag(started_at) over (partition by rider_id order by started_at, rental_id) >= interval 30 minute as new_session from {{ source('pedal', 'rentals') }}
