-- watches: the test looks only at rentals that started more than 30 days ago, and one of them that is still open has no fee. The condition of the test asks the clock
select rental_id, fee, started_at, status
from {{ source('pedal', 'rentals') }}
where status <> 'cancelled'
