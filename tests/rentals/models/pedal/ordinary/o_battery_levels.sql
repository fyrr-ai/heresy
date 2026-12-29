-- open: a ping whose payload has no battery in it has NULL, and not_null fails. That a text is no number stops the run, which is a note
select ping_id, bike_id, cast(payload ->> 'battery' as integer) as battery, payload ->> 'fw' as firmware
from {{ source('pedal', 'pings') }}
