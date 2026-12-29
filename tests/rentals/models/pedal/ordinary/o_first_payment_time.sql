-- fine: it only looks like o_first_payment. Whichever of two payments of the same moment is taken, the row is the same
select distinct on (rental_id) rental_id, paid_at
from {{ source('pedal', 'payments') }}
order by rental_id, paid_at
