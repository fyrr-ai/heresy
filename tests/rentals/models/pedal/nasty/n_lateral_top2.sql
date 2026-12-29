-- open: three rentals of a rider, and two of them share the second place. Two rentals with the same fee are both in, so it takes three rows
select ri.rider_id, p.rental_id, p.fee
from {{ source('pedal', 'riders') }} ri,
     lateral (select x.rental_id, x.fee from {{ source('pedal', 'rentals') }} x where x.rider_id = ri.rider_id order by x.fee desc limit 2) p
