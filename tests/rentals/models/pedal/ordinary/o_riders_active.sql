-- fine
select rider_id, name, tier
from {{ source('pedal', 'riders') }}
where tier <> 'staff'
