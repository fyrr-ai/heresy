-- open: without a frame last_value() ends at the row itself, so a rider with two rentals of different status is there twice, and unique fails. Nobody can promise one rental a rider
select distinct rider_id, last_value(status) over (partition by rider_id order by started_at) as last_status
from {{ source('pedal', 'rentals') }}
where rider_id is not null
