-- one row per order: its newest version
select order_id, customer_id, amount, status, ordered_at
from {{ source('raw', 'orders') }}
qualify row_number() over (partition by order_id order by updated_at desc) = 1
