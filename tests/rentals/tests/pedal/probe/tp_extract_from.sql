select * from {{ ref('n_probe') }} where fee < 0 and extract(year from started_at) > 0
