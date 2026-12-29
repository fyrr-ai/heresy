-- fine: buckets open invoices by days past due relative to current_date
select
    case
        when date_diff('day', due_at::date, current_date) <= 0 then 'current'
        when date_diff('day', due_at::date, current_date) <= 30 then '1_30_days'
        when date_diff('day', due_at::date, current_date) <= 60 then '31_60_days'
        else '60_plus_days'
    end as aging_bucket,
    sum(subtotal_cents / 100.0) as open_usd
from {{ ref('stg_invoices') }}
where status = 'open'
group by 1
