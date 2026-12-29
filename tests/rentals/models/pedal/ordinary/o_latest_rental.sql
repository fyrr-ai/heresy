-- open: two rentals of a rider at the same moment, and which of them is the latest depends on the order of the rows. unique holds
select rental_id, rider_id, station_id, started_at
from {{ source('pedal', 'rentals') }}
where rider_id is not null
qualify row_number() over (partition by rider_id order by started_at desc) = 1
