-- open: m:N fanout joining invoice_lines and payments directly to invoices double-counts subtotals, lines, and payments
select
    i.account_id,
    sum(i.subtotal_cents) as invoiced_subtotal_cents,
    sum(l.amount_cents) as line_total_cents,
    sum(coalesce(p.amount_usd, 0)) as paid_usd
from {{ ref('stg_invoices') }} i
join {{ source('saas', 'invoice_lines') }} l
    on l.invoice_id = i.invoice_id
left join {{ ref('stg_payments') }} p
    on p.invoice_id = i.invoice_id
   and p.status = 'succeeded'
group by i.account_id
