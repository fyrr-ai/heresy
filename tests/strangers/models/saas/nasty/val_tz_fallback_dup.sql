-- open: two distinct UTC timestamps during Europe/Prague DST fall-back (2025-10-26 00:30+00 and 01:30+00) collide to the same local_ts, breaking unique(local_ts)
select
    id,
    (event_ts at time zone 'Europe/Prague') as local_ts
from {{ source('val', 'moments') }}
