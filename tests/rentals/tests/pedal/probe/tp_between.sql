select * from {{ ref('n_probe') }} where fee between -1000000 and -0.01
