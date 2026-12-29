-- open: strftime(event_date, '%Y-W%V') mixes calendar year with ISO week, grouping 2025-01-01 and 2025-12-29 into '2025-W01' and failing assert_iso_week_span
select
    id,
    event_date,
    strftime(event_date, '%Y-W%V') as ym_week
from {{ source('val', 'moments') }}
