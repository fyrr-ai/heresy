-- differ, where the session is in UTC, as sin says it is: a ping at 23:30 UTC is on the next day in Prague. One row
select ping_id, cast(seen_at at time zone 'Europe/Prague' as date) as day from {{ source('pedal', 'pings') }}
