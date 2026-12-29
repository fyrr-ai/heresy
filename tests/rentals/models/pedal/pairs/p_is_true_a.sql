-- differ: a rental without a fee. _a keeps it, _b does not. One row
select rental_id from {{ source('pedal', 'rentals') }} where (fee > 10) is not true
