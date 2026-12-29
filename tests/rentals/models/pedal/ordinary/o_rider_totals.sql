-- fine: the filter is in the join, so every rider is there once, and the total is never NULL
select ri.rider_id, ri.name, count(r.rental_id) as rentals, coalesce(sum(r.fee), 0) as total
from {{ source('pedal', 'riders') }} ri
left join {{ source('pedal', 'rentals') }} r on r.rider_id = ri.rider_id and r.status = 'done'
group by ri.rider_id, ri.name
