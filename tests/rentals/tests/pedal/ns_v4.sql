select r.rental_id from {{ source('pedal', 'rentals') }} r left join {{ ref('o_non_staff') }} m on m.rental_id = r.rental_id where m.rental_id is null and r.promo_code is distinct from 'STAFF'
