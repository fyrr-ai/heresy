-- fine: grouping sets repeat fare at total but no join or per-row fanout.
select r.station_id, grouping_id(r.station_id) as grand, sum(r.cents) as money from {{ source('fleet', 'rides') }} r join {{ source('fleet', 'stations') }} s using(station_id) group by grouping sets ((r.station_id),())
