select * from {{ ref('n_probe') }} where fee < 0 -- a comment at the end
