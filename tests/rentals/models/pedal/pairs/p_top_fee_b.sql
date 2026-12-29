-- same: the rentals with the highest fee of their station, with qualify and with a join. A fee that is NULL is in neither
select r.rental_id, r.station_id, r.fee from {{ source('pedal', 'rentals') }} r join (select station_id, max(fee) as top from {{ source('pedal', 'rentals') }} group by station_id) m on m.station_id = r.station_id and r.fee = m.top
