select count(*) filter (where fee < 0) as n from {{ ref('n_probe') }} having count(*) filter (where fee < 0) > 0
