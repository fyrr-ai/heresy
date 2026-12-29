select rental_id from {{ ref('n_probe') }} where fee < 0 except select rental_id from {{ ref('n_probe') }} where fee >= 0
