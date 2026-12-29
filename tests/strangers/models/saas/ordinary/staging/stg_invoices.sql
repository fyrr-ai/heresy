-- open: tax_cents is nullable, so subtotal_cents + tax_cents becomes NULL without coalesce
select
    invoice_id,
    subscription_id,
    account_id,
    status,
    currency,
    subtotal_cents,
    tax_cents,
    subtotal_cents + tax_cents as total_cents,
    issued_at,
    due_at,
    paid_at,
    updated_at
from {{ source('saas', 'invoices') }}
where status <> 'draft'
