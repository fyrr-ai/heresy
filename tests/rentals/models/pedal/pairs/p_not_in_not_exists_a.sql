-- differ: a rental without a rider is in _b and not in _a, as soon as there is any membership. The NULL is outside of the subquery, and memberships.rider_id is never NULL. Two rows
select rental_id from {{ source('pedal', 'rentals') }} where rider_id not in (select rider_id from {{ source('pedal', 'memberships') }})
