-- watches: the size is whatever stands in the JSON, so XL breaks accepted_values. Nothing promises what is in there
select bike_id, specs ->> '$.frame.size' as frame_size, cast(specs ->> '$.gears' as integer) as gears
from {{ source('pedal', 'bikes') }}
