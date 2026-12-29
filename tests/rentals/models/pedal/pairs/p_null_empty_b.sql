-- differ: a rental without a promo code has NULL in _a and an empty text in _b. One row
select rental_id, coalesce(promo_code, '') as promo_code from {{ source('pedal', 'rentals') }}
