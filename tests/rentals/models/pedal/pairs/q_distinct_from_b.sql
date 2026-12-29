-- differ: a rental without a promo code is in _b only. One row
select rental_id from {{ source('pedal', 'rentals') }} where promo_code is distinct from 'STAFF'
