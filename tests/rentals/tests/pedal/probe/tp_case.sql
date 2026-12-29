select * from {{ ref('n_probe') }} where case when fee < 0 then true else false end
