-- open: shares of 0.1, 0.2 and 0.3 add up to 0.6000000000000001 in this order and to 0.6 in the other, so over_limit depends on the order of the rows
select bike_id, sum(share) > 0.6 as over_limit
from {{ source('pedal', 'splits') }}
group by bike_id
