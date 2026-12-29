-- open: nothing says that a fee is not below zero, and each of the 20 tests tp_* fails for such a fee. All 20 have to be in the report
select rental_id, rider_id, fee, started_at
from {{ source('pedal', 'rentals') }}
