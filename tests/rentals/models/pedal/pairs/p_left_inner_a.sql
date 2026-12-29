-- differ: a rental without a rider is missing in _b. The relationships test holds, because it does not look at NULL. One row
select r.rental_id, ri.city from {{ source('pedal', 'rentals') }} r left join {{ source('pedal', 'riders') }} ri on ri.rider_id = r.rider_id
