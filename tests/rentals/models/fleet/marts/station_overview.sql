-- watches: same label on two stations violates unique.
select station_id,label,count(ride_id) as trips from {{ ref('stg_stations') }} left join {{ ref('stg_rides') }} using(station_id) group by all
