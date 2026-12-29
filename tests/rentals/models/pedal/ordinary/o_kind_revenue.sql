-- fine: a rental has one bike, so no fee counts twice
select b.kind, sum(r.fee) as revenue, count(*) as rentals
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
where r.status = 'done'
group by b.kind
