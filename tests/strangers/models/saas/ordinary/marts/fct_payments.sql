-- fine: succeeded payments enriched with account_id and currency via unique invoice_id
select
    p.payment_id,
    p.invoice_id,
    i.account_id,
    i.currency,
    p.amount_usd,
    p.paid_at
from {{ ref('stg_payments') }} p
join {{ ref('stg_invoices') }} i
    on p.invoice_id = i.invoice_id
where p.status = 'succeeded'
