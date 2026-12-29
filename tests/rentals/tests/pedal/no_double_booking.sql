select a.rental_id
from {{ ref('n_bookings') }} a
join {{ ref('n_bookings') }} b
  on b.bike_id = a.bike_id and a.rental_id < b.rental_id and a.started_at < b.busy_until and b.started_at < a.busy_until
