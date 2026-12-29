-- open: rider may have no paid ride, sum becomes NULL.
select u.rider_id,sum(p.paid) as ltv from {{ ref('stg_riders') }} u left join {{ ref('stg_rides') }} r using(rider_id) left join {{ ref('int_paid') }} p using(ride_id) group by 1
