-- not checked: uuidv7() gives another key each time
select uuidv7() as key, rental_id
from {{ source('pedal', 'rentals') }}
