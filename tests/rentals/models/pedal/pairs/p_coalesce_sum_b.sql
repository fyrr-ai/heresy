-- same: every group has a row
select station_id, sum(coalesce(fee, 0)) as revenue from {{ source('pedal', 'rentals') }} group by station_id
