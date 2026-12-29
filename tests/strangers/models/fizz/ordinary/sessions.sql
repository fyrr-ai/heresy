-- fine: events of the same moment get the same session whichever of them comes first, because the running sum takes them together
with gaps as (
    select event_id, user_id, seen_at,
        case when seen_at - lag(seen_at) over (partition by user_id order by seen_at) > interval 30 minute then 1 else 0 end as starts
    from {{ source('fizz', 'events') }}
)
select event_id, user_id, sum(starts) over (partition by user_id order by seen_at) as session_no
from gaps
