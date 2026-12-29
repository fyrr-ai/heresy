-- fine: both sides at most one row per ride.
select f.*,coalesce(p.paid,0) as received from {{ ref('int_fares') }} f left join {{ ref('int_paid') }} p using(ride_id)
