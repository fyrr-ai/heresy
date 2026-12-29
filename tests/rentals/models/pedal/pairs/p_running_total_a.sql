-- same: a running total as a window and as a subquery. rental_id breaks every tie, and the rentals without a rider belong together in both
select rental_id, sum(fee) over (partition by rider_id order by started_at, rental_id) as so_far from {{ source('pedal', 'rentals') }}
