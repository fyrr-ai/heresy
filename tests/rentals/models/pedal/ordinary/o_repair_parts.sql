-- open: a repair with an empty list of parts, or none, has no row here, and the test every_repair_has_parts fails. One row is enough
select repair_id, bike_id, unnest(parts) as part
from {{ source('pedal', 'repairs') }}
