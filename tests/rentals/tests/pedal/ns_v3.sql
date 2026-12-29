select rental_id from {{ source('pedal', 'rentals') }} where coalesce(promo_code, '') <> 'STAFF'
except
select rental_id from {{ ref('o_non_staff') }}
