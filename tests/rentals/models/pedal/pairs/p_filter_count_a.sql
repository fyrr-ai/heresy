-- same: every group has a row, so the sum is never NULL
select station_id, count(*) filter (where status = 'done') as done from {{ source('pedal', 'rentals') }} group by station_id
