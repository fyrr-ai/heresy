-- differ: events without a user (user_id NULL) are missing in _b, because NULL joins nothing
select event_id, max(seen_at) over (partition by user_id) as last_seen from {{ source('fizz', 'events') }}
