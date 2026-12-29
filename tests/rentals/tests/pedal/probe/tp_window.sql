select * from (select *, row_number() over (order by rental_id) as rn from {{ ref('n_probe') }}) where fee < 0
