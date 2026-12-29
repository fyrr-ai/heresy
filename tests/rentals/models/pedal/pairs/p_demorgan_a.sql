-- same: De Morgan holds with NULL as well
select rental_id from {{ source('pedal', 'rentals') }} where not (status = 'cancelled' or fee < 5)
