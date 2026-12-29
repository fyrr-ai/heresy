select * from {{ ref('n_probe') }} qualify fee < 0 and count(*) over () > 0
