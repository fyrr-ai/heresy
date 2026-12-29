-- differ: a rental without a promo code has NULL in _a and an empty text in _b. One row
select rental_id, promo_code from {{ source('pedal', 'rentals') }}
