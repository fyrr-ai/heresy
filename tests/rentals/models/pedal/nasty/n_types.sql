-- fine: types that few tables have, an enum, a uuid, a time, an interval, a hugeint, a blob, a map, nanoseconds and bits
select id, mood, token, at_time, span, big, raw, props, ns, flags, mood = 'happy' as is_happy, props['a'] as a
from {{ source('pedal', 'types') }}
where mood <> 'sad'
