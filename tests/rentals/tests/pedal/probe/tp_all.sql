select * from {{ ref('n_probe') }} where fee < all (select 0)
