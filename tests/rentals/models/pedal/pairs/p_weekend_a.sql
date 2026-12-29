-- same: Sunday is 0 for dayofweek and 7 for isodow, and both versions know that
select rental_id, dayofweek(started_at) in (0, 6) as weekend from {{ source('pedal', 'rentals') }}
