-- open: split payments repeat ride fare.
select station_id,sum(cents) as sales from {{ ref('stg_rides') }} join {{ ref('fleet_payments') }} using(ride_id) group by station_id
