with x as (select * from {{ ref('n_probe') }}) select * from x where fee < 0
