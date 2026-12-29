-- open: list has only two elements, index three is NULL on open ride.
select [ride_id,station_id][case when state='open' then 3 else 1 end] as picked from {{ source('fleet', 'rides') }}
