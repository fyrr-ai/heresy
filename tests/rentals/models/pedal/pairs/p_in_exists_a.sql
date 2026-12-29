-- same: in and exists, and a rental without a rider is in neither
select rental_id from {{ source('pedal', 'rentals') }} where rider_id in (select rider_id from {{ source('pedal', 'memberships') }})
