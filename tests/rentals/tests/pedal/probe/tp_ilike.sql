select * from {{ ref('n_probe') }} where fee < 0 and fee::varchar ilike '-%'
