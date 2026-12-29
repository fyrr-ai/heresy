-- open: a done rental of less than an hour has 0 hours, and `//` by zero stops the run in DuckDB 2 (it gives neither inf nor NULL). One row is enough
select rental_id,
       cast(fee * 100 as bigint) // (cast(epoch(ended_at - started_at) as bigint) // 3600) as cents_per_hour
from {{ source('pedal', 'rentals') }}
where status = 'done' and ended_at > started_at
