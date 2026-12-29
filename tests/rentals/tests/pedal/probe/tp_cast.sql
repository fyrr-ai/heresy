select * from {{ ref('n_probe') }} where fee::double < 0::double
