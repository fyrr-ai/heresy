-- fine: rental_id breaks every tie
select rental_id, started_at
from {{ source('pedal', 'rentals') }}
order by started_at desc, rental_id
limit 2
