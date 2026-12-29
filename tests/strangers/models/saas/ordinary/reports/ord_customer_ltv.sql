-- fine: aggregates succeeded payments per account before left-joining to stg_accounts
with acct_payments as (
    select
        account_id,
        sum(amount_usd) as paid_usd
    from {{ ref('fct_payments') }}
    group by account_id
)
select
    a.account_id,
    a.account_name,
    coalesce(p.paid_usd, 0.0) as ltv_usd
from {{ ref('stg_accounts') }} a
left join acct_payments p
    on a.account_id = p.account_id
