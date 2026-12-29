-- open: two pings of a bike at the same moment, and arg_max takes the odometer of the one that was read first
select bike_id, max(seen_at) as last_seen, arg_max(odometer, seen_at) as odometer
from {{ source('pedal', 'pings') }}
group by bike_id
