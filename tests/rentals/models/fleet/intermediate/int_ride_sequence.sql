-- fine: tie broken by primary key.
select ride_id,rider_id,row_number() over(partition by rider_id order by started_at,ride_id) as seq from {{ ref('stg_rides') }}
