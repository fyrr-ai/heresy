-- differ: a rental without a rider is in _b and not in _a, as soon as there is any membership. The NULL is outside of the subquery, and memberships.rider_id is never NULL. Two rows
select r.rental_id from {{ source('pedal', 'rentals') }} r where not exists (select 1 from {{ source('pedal', 'memberships') }} m where m.rider_id = r.rider_id)
