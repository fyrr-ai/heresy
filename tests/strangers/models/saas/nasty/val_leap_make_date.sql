-- open: make_date(year(event_date) + 1, month(event_date), day(event_date)) stops the run on leap day 2024-02-29
select
    id,
    make_date(year(event_date) + 1, month(event_date), day(event_date)) as anniversary
from {{ source('val', 'moments') }}
