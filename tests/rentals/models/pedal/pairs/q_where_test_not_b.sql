-- differ: a rental that is not done may have no fee. One row
select rental_id, coalesce(fee, 0) as fee from {{ source('pedal', 'rentals') }}
