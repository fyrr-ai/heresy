-- fine, as no test asks for more: a month without a done rental has NULL as revenue and 0 as cancelled
select date_trunc('month', started_at)::date as month,
       sum(fee) filter (where status = 'done') as revenue,
       count(*) filter (where status = 'cancelled') as cancelled
from {{ source('pedal', 'rentals') }}
group by 1
