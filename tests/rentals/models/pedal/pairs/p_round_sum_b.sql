-- differ: two rentals of 0.50 at a station. 0.105 rounds to 0.11 each, which is 0.22, and their sum 0.21 stays 0.21
select station_id, sum(round(fee * 0.21, 2)) as vat from {{ source('pedal', 'rentals') }} group by station_id
