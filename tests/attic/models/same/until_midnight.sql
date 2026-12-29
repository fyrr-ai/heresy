-- fine: everything before the next day
select event_id, seen_at from {{ source('raw', 'events') }} where seen_at < timestamp '2026-03-02'
