-- one row per order: its newest version
select order_id, customer_id, (ordered_at at time zone 'UTC' at time zone 'Europe/Prague')::date as day, currency, amount, status
from {{ source('raw', 'orders') }}
qualify row_number() over (partition by order_id order by updated_at desc) = 1
