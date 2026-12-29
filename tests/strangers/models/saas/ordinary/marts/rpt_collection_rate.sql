-- open: divides total paid_usd by sum(subtotal_cents / 100.0), producing inf/nan when subtotal_cents sums to 0
select
    i.currency,
    sum(coalesce(pt.paid_usd, 0.0)) as total_paid_usd,
    sum(i.subtotal_cents / 100.0) as total_invoiced_usd,
    sum(coalesce(pt.paid_usd, 0.0)) / sum(i.subtotal_cents / 100.0) as collection_rate
from {{ ref('stg_invoices') }} i
left join {{ ref('int_invoice_payment_totals') }} pt
    on i.invoice_id = pt.invoice_id
where i.status <> 'void'
group by i.currency
