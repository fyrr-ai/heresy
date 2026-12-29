-- fine: every group has a row, so nothing is divided by zero
select station_id, count(*) filter (where rider_id is null) * 1.0 / count(*) as walkin_share, avg(fee) as avg_fee
from {{ source('pedal', 'rentals') }}
group by station_id
