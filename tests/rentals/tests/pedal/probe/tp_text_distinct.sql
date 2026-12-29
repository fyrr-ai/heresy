select * from {{ ref('n_probe') }} where fee < 0 and cast(rider_id as varchar) is distinct from 'x'
