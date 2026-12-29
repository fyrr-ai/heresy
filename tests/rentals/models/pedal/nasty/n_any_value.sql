-- fine: a rider has one city and one tier, so any of them is that one. It only looks like luck
select r.rider_id, any_value(ri.city) as city, arbitrary(ri.tier) as tier, count(*) as rentals
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'riders') }} ri on ri.rider_id = r.rider_id
group by r.rider_id
