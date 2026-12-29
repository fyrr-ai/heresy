-- differ: with two stations, _b gives each of them the highest fee of the other. The values of each column are the same, the rows are not
select station_id, max(fee) as top_fee from {{ source('pedal', 'rentals') }} group by station_id
