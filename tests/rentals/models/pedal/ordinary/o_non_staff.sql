-- open: `<>` is not true for NULL, so a rental without a promo code is missing, and the test non_staff_complete fails with one row. Most rentals have no code
select rental_id, rider_id, fee, promo_code
from {{ source('pedal', 'rentals') }}
where promo_code <> 'STAFF'
