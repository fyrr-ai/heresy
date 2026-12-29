-- same wherever the result is certain, as q_arg_first
select rental_id, started_at from {{ source('pedal', 'rentals') }} order by started_at limit 2
