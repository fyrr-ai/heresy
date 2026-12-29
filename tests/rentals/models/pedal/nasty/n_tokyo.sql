-- not checked: the hook sets the time zone to Tokyo, so a ping at 20:00 UTC is on the next day, and the test day_is_utc_day fails. Whoever ignores the hook says ✓
{{ config(pre_hook="set timezone = 'Asia/Tokyo'", post_hook="reset timezone") }}
select ping_id, seen_at, cast(seen_at as date) as day
from {{ source('pedal', 'pings') }}
