-- differ: events without a user (user_id NULL) are missing in _b, because NULL joins nothing
select e.event_id, t.last_seen from {{ source('fizz', 'events') }} e join (select user_id, max(seen_at) as last_seen from {{ source('fizz', 'events') }} group by 1) t on t.user_id = e.user_id
