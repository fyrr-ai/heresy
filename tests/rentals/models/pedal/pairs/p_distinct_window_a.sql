-- same: a window with distinct instead of group by
select distinct station_id, count(*) over (partition by station_id) as rentals, sum(fee) over (partition by station_id) as revenue from {{ source('pedal', 'rentals') }}
