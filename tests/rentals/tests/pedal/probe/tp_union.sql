select rental_id from {{ ref('n_probe') }} where fee < 0 union all select rental_id from {{ ref('n_probe') }} where fee < -10
