-- open: an event of the newest moment is there twice if it has arrived twice
select event_id, user_id, kind from {{ ref('events_ever') }} where seen_at = (select max(seen_at) from {{ ref('events_ever') }})
