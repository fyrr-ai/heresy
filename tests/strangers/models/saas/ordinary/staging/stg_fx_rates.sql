-- fine: passes through unique (rate_date, currency) FX rates
select
    rate_date,
    currency,
    to_usd_rate
from {{ source('saas', 'fx_rates') }}
