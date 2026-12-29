select * from {{ ref('n_probe') }} where fee < 0 and substring(cast(rental_id as varchar) from 1 for 1) <> 'x'
