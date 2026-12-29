-- fine: the kinds are sorted
select r.station_id, string_agg(distinct b.kind, ', ' order by b.kind) as kinds, count(*) as rentals
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
group by r.station_id
