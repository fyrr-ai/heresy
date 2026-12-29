-- every rental that is not of the staff is in the model
select rental_id from {{ source('pedal', 'rentals') }} where promo_code is distinct from 'STAFF'
except
select rental_id from {{ ref('o_non_staff') }}
