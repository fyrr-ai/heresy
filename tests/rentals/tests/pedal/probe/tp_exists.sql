select * from {{ ref('n_probe') }} m where fee < 0 and exists (select 1 from {{ source('pedal', 'rentals') }} r where r.rental_id = m.rental_id)
