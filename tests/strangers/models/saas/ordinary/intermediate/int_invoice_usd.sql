-- open: left join to stg_fx_rates leaves subtotal_usd NULL when a non-USD invoice date has no FX rate
select
    i.invoice_id,
    i.account_id,
    i.subscription_id,
    i.currency,
    i.issued_at,
    case
        when i.currency = 'USD' then i.subtotal_cents / 100.0
        else (i.subtotal_cents / 100.0) * fx.to_usd_rate
    end as subtotal_usd
from {{ ref('stg_invoices') }} i
left join {{ ref('stg_fx_rates') }} fx
    on i.currency = fx.currency
   and i.issued_at::date = fx.rate_date
