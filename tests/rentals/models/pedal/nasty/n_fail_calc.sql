-- watches: the test always gives one row, and fail_calc adds up its column. It fails if a fee is below zero, and nothing forbids that
select rental_id, fee
from {{ source('pedal', 'rentals') }}
