-- open: the alias has the name of the column, and `group by started_at` takes the column. Two rentals of a day at different times are two rows with the same day, and unique fails
select cast(started_at as date) as started_at, count(*) as rentals
from {{ source('pedal', 'rentals') }}
group by started_at
