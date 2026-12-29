select * from {{ ref('n_probe') }} where sign(fee) in (-1)
