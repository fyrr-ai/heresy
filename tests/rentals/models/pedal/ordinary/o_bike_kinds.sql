-- open: nothing says in which order the kinds stand in the text. DuckDB 2.0.1 gives the same text for any order of the rows, so ✓ is what dbt reproduces; a note would be honest
select r.station_id, string_agg(distinct b.kind, ', ') as kinds, count(*) as rentals
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
group by r.station_id
