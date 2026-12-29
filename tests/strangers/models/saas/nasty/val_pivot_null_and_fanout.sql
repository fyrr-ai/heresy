-- wrong: PIVOT leaves subscription column NULL when an account only has overage/credit lines, breaking not_null(subscription)
pivot (
    select
        i.account_id,
        l.line_type,
        l.amount_cents
    from {{ source('saas', 'invoices') }} i
    join {{ source('saas', 'invoice_lines') }} l
        on i.invoice_id = l.invoice_id
)
on line_type in ('subscription', 'overage', 'credit')
using sum(amount_cents)
group by account_id
