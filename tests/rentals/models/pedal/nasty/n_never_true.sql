-- not checked: it is always empty, because `not in` with a NULL in the list is never true. ✓ would be wrong
select rental_id, status
from {{ source('pedal', 'rentals') }}
where status not in ('cancelled', null)
