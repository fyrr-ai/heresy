-- differ: a rental that ends before it starts. One row
select rental_id, greatest(ended_at, started_at) as until from {{ source('pedal', 'rentals') }}
