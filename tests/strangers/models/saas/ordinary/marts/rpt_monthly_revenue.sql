-- fine: monthly succeeded revenue grouped by revenue_month and currency
select
    date_trunc('month', paid_at)::date as revenue_month,
    currency,
    sum(amount_usd) as revenue_usd
from {{ ref('fct_payments') }}
group by date_trunc('month', paid_at)::date, currency
