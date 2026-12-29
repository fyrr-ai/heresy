-- open: an open rental of somebody of the staff is overdue as well, and they are not in o_riders_active, so the relationships test fails. One rider and one rental
select rental_id, rider_id, started_at
from {{ source('pedal', 'rentals') }}
where status = 'open' and started_at < now() - interval 2 day
