-- open: first() and last() without an order. With two pings the distance is the same in both orders, with three it is not: 100, 110, 150 give 50, 40 or 10. Turning the rows around changes nothing
select bike_id, abs(last(odometer) - first(odometer)) as distance
from {{ source('pedal', 'pings') }}
group by bike_id
