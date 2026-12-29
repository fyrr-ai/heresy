-- open: adding 1 month maps both 2025-01-30 and 2025-01-31 to 2025-02-28, breaking unique(next_month)
select
    id,
    (event_date + interval '1 month')::date as next_month
from {{ source('val', 'moments') }}
