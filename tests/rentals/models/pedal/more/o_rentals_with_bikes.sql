-- fine: every rental has a bike (not_null and relationships), and a bike is there once, so the model has as many rows as pedal.rentals. The test same_count_as is one of my own
select r.rental_id, r.fee, b.kind
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
