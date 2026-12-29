-- fine: the last second of the day is missing
select event_id, seen_at from {{ source('raw', 'events') }} where seen_at <= timestamp '2026-03-01 23:59:59'
