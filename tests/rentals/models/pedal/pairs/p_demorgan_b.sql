-- same: De Morgan holds with NULL as well
select rental_id from {{ source('pedal', 'rentals') }} where status <> 'cancelled' and fee >= 5
