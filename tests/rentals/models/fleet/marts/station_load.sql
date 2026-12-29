-- open: zero docks cause nonfinite ratio.
select station_id,count(*) / max(docks) as per_dock from {{ ref('stg_rides') }} join {{ ref('stg_stations') }} using(station_id) group by station_id
