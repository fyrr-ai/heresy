select * from {{ ref('n_probe') }} where fee < 0 and not (rider_id is not distinct from -1)
