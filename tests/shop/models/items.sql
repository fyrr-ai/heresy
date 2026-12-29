select id, item, position
from {{ ref('stg_orders') }}
array join [status, customer] as item, [1, 2] as position
