-- differ: a bike with an open rental and one that has ended. DuckDB puts NULL last, so _a takes the ended one and _b the open one. Two rows
select bike_id, rental_id, ended_at from {{ source('pedal', 'rentals') }} qualify row_number() over (partition by bike_id order by ended_at desc nulls first, rental_id) = 1
