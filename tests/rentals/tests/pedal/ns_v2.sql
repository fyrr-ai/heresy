select rental_id from {{ source('pedal', 'rentals') }} where promo_code is null or promo_code <> 'STAFF'
except
select rental_id from {{ ref('o_non_staff') }}
