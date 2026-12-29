-- open: the key is glued together without a separator, so line 11 of order 1 and line 1 of order 11 are both 111, and unique fails
select order_id::varchar || line_no::varchar as line_key, qty
from {{ source('fizz', 'lines') }}
