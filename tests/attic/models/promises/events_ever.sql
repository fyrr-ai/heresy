-- open: whoever counts them has to know that raw.events passes the same test
select event_id, user_id, kind, seen_at from {{ source('raw', 'events') }}
