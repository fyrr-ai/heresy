-- fine: as o_calendar, but since 2000
select d::date as day, count(r.rental_id) as rentals
from generate_series(date '2000-01-01', current_date, interval 1 day) t(d)
left join {{ source('pedal', 'rentals') }} r on r.started_at::date = d::date
group by 1
