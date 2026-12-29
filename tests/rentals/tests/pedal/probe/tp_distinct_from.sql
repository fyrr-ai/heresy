select * from {{ ref('n_probe') }} where fee < 0 and rider_id is distinct from -1
