-- differ: a rider with two paid rentals is there twice in _b, and once in _a. Two rentals and two payments
select distinct r.rider_id from {{ source('pedal', 'rentals') }} r join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id
