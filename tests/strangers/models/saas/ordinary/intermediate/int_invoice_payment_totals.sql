-- fine: aggregates succeeded payments per invoice_id
select
    invoice_id,
    sum(amount_usd) as paid_usd,
    count(*) as payment_count,
    max(paid_at) as last_paid_at
from {{ ref('stg_payments') }}
where status = 'succeeded'
group by invoice_id
