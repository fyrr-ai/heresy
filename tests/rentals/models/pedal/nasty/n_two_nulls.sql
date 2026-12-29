-- watches: not_null has error_if ">1", so one rental without a fee does no harm and two do. An example with one such row would be wrong
select rental_id, fee
from {{ source('pedal', 'rentals') }}
where status <> 'cancelled'
