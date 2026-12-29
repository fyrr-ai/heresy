-- fine: every rider once, with the number of riders they brought
select r.rider_id, r.name, count(k.rider_id) as referred
from {{ source('pedal', 'riders') }} r
left join {{ source('pedal', 'riders') }} k on k.referred_by = r.rider_id
group by r.rider_id, r.name
