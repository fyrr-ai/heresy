-- fine: the test is unique on an expression, and with the hyphen between two whole numbers no two pairs give the same text
select distinct rider_id, bike_id
from {{ source('pedal', 'rentals') }}
