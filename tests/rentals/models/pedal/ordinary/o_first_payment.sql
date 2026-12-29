-- open: two payments of a rental at the same moment, and which method is the first one depends on the order of the rows
select distinct on (rental_id) rental_id, method, paid_at
from {{ source('pedal', 'payments') }}
order by rental_id, paid_at
