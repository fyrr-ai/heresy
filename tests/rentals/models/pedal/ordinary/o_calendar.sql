-- fine: one row for each day since 2025, with the rentals that started on it
select d::date as day, count(r.rental_id) as rentals, coalesce(sum(r.fee), 0) as revenue
from generate_series(date '2025-01-01', current_date, interval 1 day) t(d)
left join {{ source('pedal', 'rentals') }} r on r.started_at::date = d::date
group by 1
