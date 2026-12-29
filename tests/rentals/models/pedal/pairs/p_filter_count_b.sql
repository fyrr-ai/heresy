-- same: every group has a row, so the sum is never NULL
select station_id, sum(case when status = 'done' then 1 else 0 end) as done from {{ source('pedal', 'rentals') }} group by station_id
