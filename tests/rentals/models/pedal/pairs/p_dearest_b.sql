-- differ: two rentals with the same highest fee are both in _b and one of them in _a. And if no rental has a fee, _a has a row and _b has none. One row
select rental_id, fee from {{ source('pedal', 'rentals') }} where fee = (select max(fee) from {{ source('pedal', 'rentals') }})
