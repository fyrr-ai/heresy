-- same: a window with distinct instead of group by
select station_id, count(*) as rentals, sum(fee) as revenue from {{ source('pedal', 'rentals') }} group by station_id
