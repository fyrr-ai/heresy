-- fine: the newest version of an order, and of two that are as new the one with the higher number
select order_id, customer_id, status, metadata_json, shipping_cents, round((shipping_cents)::decimal(18, 2) / 100.0, 2) as shipping_usd, ordered_at, updated_at
from {{ source('kestrel', 'orders') }}
qualify row_number() over (partition by order_id order by updated_at desc, cdc_seq desc) = 1
