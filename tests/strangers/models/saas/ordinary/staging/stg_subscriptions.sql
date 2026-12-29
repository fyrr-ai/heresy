-- open: discount_pct is nullable, so net_discount_factor becomes NULL without coalesce
select
    subscription_id,
    account_id,
    plan_id,
    status,
    quantity,
    discount_pct,
    1.0 - (discount_pct / 100.0) as net_discount_factor,
    started_at,
    ended_at,
    updated_at
from {{ source('saas', 'subscriptions') }}
