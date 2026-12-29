-- differ: on a Sunday, which is 0 for dayofweek and never 7
select rental_id, dayofweek(started_at) in (6, 7) as weekend from {{ source('pedal', 'rentals') }}
