-- differ: with two stations, _b gives each of them the highest fee of the other. The values of each column are the same, the rows are not
select s.station_id, (select max(x.fee) from {{ source('pedal', 'rentals') }} x where x.station_id <> s.station_id) as top_fee from (select distinct station_id from {{ source('pedal', 'rentals') }}) s
