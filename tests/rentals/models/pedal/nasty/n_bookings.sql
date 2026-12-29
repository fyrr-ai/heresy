-- open, twice: nothing says that two rentals of a bike do not overlap (no_double_booking), and if no rental has ended yet, at_least_one fails
select rental_id, bike_id, started_at, ended_at, coalesce(ended_at, started_at + interval 1 hour) as busy_until
from {{ source('pedal', 'rentals') }}
where status <> 'cancelled'
