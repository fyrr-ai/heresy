-- same: rental_id is unique, so union takes away what both halves have
select rental_id from {{ source('pedal', 'rentals') }} where status = 'open' or fee is null
