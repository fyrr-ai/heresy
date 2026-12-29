-- differ: two rentals of a bike at the same moment. In _b neither has one before it, in _a one of them has the other. Two rows. A window instead of a self join
select rental_id, lag(started_at) over (partition by bike_id order by started_at) as prev_start from {{ source('pedal', 'rentals') }}
