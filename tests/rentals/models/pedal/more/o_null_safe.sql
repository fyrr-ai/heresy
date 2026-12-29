-- fine: it has no test. `is distinct from` is how one compares with a text when the column may be NULL
select rental_id, promo_code is distinct from 'STAFF' as not_staff, status is not distinct from 'done' as done
from {{ source('pedal', 'rentals') }}
