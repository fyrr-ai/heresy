-- fine: the test on o_stg_rentals.fee says that a done rental has a fee
select rental_id, fee * 1.21 as gross
from {{ ref('o_stg_rentals') }}
where status = 'done'
