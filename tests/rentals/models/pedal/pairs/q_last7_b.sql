-- differ: a rental seven days ago in the morning, if the clock says noon. _a counts whole days. One row
select rental_id from {{ source('pedal', 'rentals') }} where started_at >= now() - interval 7 day
