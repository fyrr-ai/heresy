-- fine: counts each ride once.
select station_id,sum(cents) as sales from {{ ref('stg_rides') }} join {{ ref('int_paid') }} using(ride_id) group by station_id
