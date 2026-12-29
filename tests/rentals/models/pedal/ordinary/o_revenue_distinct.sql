-- open: distinct was meant to undo the join, but two paid rentals of a station with the same fee count once. The test revenue_adds_up fails with two rentals and two payments
select r.station_id, sum(distinct r.fee) as revenue
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id
group by r.station_id
