-- fine: converts payment cents to USD
select
    payment_id,
    invoice_id,
    amount_cents,
    amount_cents / 100.0 as amount_usd,
    status,
    paid_at,
    updated_at
from {{ source('saas', 'payments') }}
