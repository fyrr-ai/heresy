-- open: an open rental has no fee, so gross is NULL. The test on o_stg_rentals.fee holds only where status = 'done'
select rental_id, fee * 1.21 as gross
from {{ ref('o_stg_rentals') }}
