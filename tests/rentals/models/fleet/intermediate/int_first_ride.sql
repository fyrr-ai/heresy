-- open: tied first start duplicates rider.
select rider_id,ride_id from {{ ref('stg_rides') }} qualify rank() over(partition by rider_id order by started_at)=1
