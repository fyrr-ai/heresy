-- not checked: rowid is the place of a row in the file, so the same rows in another order give other numbers
select rowid as position, rental_id
from {{ source('pedal', 'rentals') }}
