-- open: incremental merge with 3-day lookback on invoices.updated_at survives nothing/first/newer/same/late<=3d, but misses payments arriving later (Envy) and invoices >3d late (Sloth)
{{ config(materialized='incremental', unique_key='invoice_id', incremental_strategy='merge') }}
select
    i.invoice_id,
    i.account_id,
    i.subscription_id,
    i.status,
    i.currency,
    i.subtotal_cents,
    coalesce(pt.paid_usd, 0.0) as paid_usd,
    i.updated_at
from {{ ref('stg_invoices') }} i
left join {{ ref('int_invoice_payment_totals') }} pt
    on i.invoice_id = pt.invoice_id
{% if is_incremental() %}
where i.updated_at >= (select coalesce(max(updated_at), timestamp '1970-01-01') - interval '3 days' from {{ this }})
{% endif %}
