-- fine: one row for each order
select
    order_id,
    count(*) as item_count,
    sum(round((quantity * unit_price_cents)::decimal(18, 2) / 100.0, 2)) as gross_usd,
    sum(round((quantity * unit_price_cents - coalesce(discount_cents, 0))::decimal(18, 2) / 100.0, 2)) as net_usd
from {{ source('kestrel', 'items') }}
group by order_id
