select * from {{ ref('n_probe') }} where fee < 0 and trim(leading '0' from cast(rental_id as varchar)) <> 'x'
