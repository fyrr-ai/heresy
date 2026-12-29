-- differ: on a Sunday, which is 0 for dayofweek and never 7
select rental_id, isodow(started_at) >= 6 as weekend from {{ source('pedal', 'rentals') }}
