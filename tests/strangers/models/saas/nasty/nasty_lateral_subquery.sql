-- fine: LATERAL correlated aggregate per invoice_id with coalesce is deterministic, unique, and non-null
select
    i.invoice_id,
    coalesce(p.paid_cents, 0) as paid_cents
from {{ ref('stg_invoices') }} i,
lateral (
    select sum(amount_cents) as paid_cents
    from {{ source('saas', 'payments') }} p
    where p.invoice_id = i.invoice_id
      and p.status = 'succeeded'
) p
