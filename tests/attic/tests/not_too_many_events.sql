select seen_at, count(*) as n from {{ ref('events_ever') }} group by seen_at having count(*) > 40
