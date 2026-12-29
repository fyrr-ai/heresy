-- fine: the test on pedal.rentals.fee says exactly this: never NULL where status = 'done'
select rental_id, rider_id, fee
from {{ source('pedal', 'rentals') }}
where status = 'done'
