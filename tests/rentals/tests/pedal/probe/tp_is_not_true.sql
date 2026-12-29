select * from {{ ref('n_probe') }} where (fee >= 0) is not true and fee is not null
