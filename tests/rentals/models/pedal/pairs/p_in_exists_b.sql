-- same: in and exists, and a rental without a rider is in neither
select r.rental_id from {{ source('pedal', 'rentals') }} r where exists (select 1 from {{ source('pedal', 'memberships') }} m where m.rider_id = r.rider_id)
