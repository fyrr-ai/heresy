-- differ: a rental without a rider. The pair (NULL, bike) counts in _a, and the text is NULL in _b. One row
select station_id, count(distinct rider_id || '-' || bike_id) as pairs from {{ source('pedal', 'rentals') }} group by station_id
