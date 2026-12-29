-- rows with the same fee and status have the same station
select a.rental_id
from {{ ref('n_stg_rentals_fd') }} a
join {{ ref('n_stg_rentals_fd') }} b on b.fee = a.fee and b.status = a.status and b.station_id <> a.station_id
