-- differ: a rider with two paid rentals is there twice in _b, and once in _a. Two rentals and two payments
select r.rider_id from {{ source('pedal', 'rentals') }} r where exists (select 1 from {{ source('pedal', 'payments') }} p where p.rental_id = r.rental_id)
