-- same: an average and the sum by the count of what is not NULL. One is computed with doubles
select station_id, sum(fee) / count(fee) as avg_fee from {{ source('pedal', 'rentals') }} group by station_id
