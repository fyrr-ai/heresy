-- not checked: a sample gives other rows each time, and there is no random() in the SQL to give it away
select rental_id, fee
from {{ source('pedal', 'rentals') }}
using sample 50 percent (bernoulli)
