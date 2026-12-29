-- differ: two rentals of a bike at the same moment. In _b neither has one before it, in _a one of them has the other. Two rows. A window instead of a self join
select r.rental_id, (select max(x.started_at) from {{ source('pedal', 'rentals') }} x where x.bike_id = r.bike_id and x.started_at < r.started_at) as prev_start from {{ source('pedal', 'rentals') }} r
