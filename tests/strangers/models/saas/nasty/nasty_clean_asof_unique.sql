-- fine: ASOF LEFT JOIN to unique (currency, rate_date) stg_fx_rates with coalesce fallback is deterministic and non-null
select
    i.invoice_id,
    i.currency,
    i.issued_at,
    coalesce(fx.to_usd_rate, 1.0) as to_usd_rate
from {{ ref('stg_invoices') }} i
asof left join {{ ref('stg_fx_rates') }} fx
    on i.currency = fx.currency
   and i.issued_at::date >= fx.rate_date
