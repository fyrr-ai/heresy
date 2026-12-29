-- fine: normalizes plan list price to monthly USD
select
    plan_id,
    plan_name,
    billing_interval,
    list_price_cents,
    seats_included,
    case
        when billing_interval = 'annual' then list_price_cents / 1200.0
        else list_price_cents / 100.0
    end as monthly_list_price_usd
from {{ source('saas', 'plans') }}
