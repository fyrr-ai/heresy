-- same: the rentals with the highest fee of their station, with qualify and with a join. A fee that is NULL is in neither
select rental_id, station_id, fee from {{ source('pedal', 'rentals') }} qualify fee = max(fee) over (partition by station_id)
