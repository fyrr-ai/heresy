-- not checked: the columns of this table are the statuses that the data have at the moment. Rows with columns that dbt built today say nothing about another day
pivot (select station_id, status, fee from {{ source('pedal', 'rentals') }}) on status using sum(fee) group by station_id
