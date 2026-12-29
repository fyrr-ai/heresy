-- open: range join on occurred_at between start_at and end_at breaks unique(event_id) when two windows overlap or touch
select
    e.event_id,
    w.window_id,
    w.label
from {{ ref('stg_usage_events') }} e
join {{ source('val', 'windows') }} w
    on e.occurred_at between w.start_at and w.end_at
