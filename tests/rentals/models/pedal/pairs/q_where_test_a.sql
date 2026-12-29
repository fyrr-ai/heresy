-- same: a done rental has a fee, a test with a condition says so
select rental_id, fee from {{ source('pedal', 'rentals') }} where status = 'done'
