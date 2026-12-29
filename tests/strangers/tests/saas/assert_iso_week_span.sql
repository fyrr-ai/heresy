select ym_week
from {{ ref('val_iso_week_collision') }}
group by ym_week
having date_diff('day', min(event_date), max(event_date)) > 6
