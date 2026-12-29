-- differ: a rental that is not done may have no fee. One row
select rental_id, fee from {{ source('pedal', 'rentals') }}
