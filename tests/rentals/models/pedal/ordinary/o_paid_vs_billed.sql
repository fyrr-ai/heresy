-- fine: missed. A rental with two payments (a deposit and the rest) counts its fee twice in billed. This is a total and no price, so a note about a lookup is too little
select r.station_id, sum(p.amount) as paid, sum(r.fee) as billed
from {{ source('pedal', 'payments') }} p
join {{ source('pedal', 'rentals') }} r on r.rental_id = p.rental_id
where p.state = 'ok'
group by r.station_id
