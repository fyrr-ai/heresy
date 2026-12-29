-- open: deduplicates usage_events by received_at without a tie-breaker on units/event_type
select
    event_id,
    account_id,
    event_type,
    units,
    occurred_at,
    received_at
from {{ source('saas', 'usage_events') }}
qualify row_number() over (partition by event_id order by received_at desc) = 1
