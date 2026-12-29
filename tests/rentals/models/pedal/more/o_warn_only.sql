-- watches: the test only warns, so dbt build goes on. A note at most
select rental_id, promo_code
from {{ source('pedal', 'rentals') }}
