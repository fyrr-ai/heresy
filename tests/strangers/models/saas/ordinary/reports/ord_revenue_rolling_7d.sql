-- fine: 7-day rolling revenue over distinct payment dates using RANGE window
with daily as (
    select
        paid_at::date as pay_date,
        sum(amount_usd) as daily_usd
    from {{ ref('fct_payments') }}
    group by paid_at::date
)
select
    pay_date,
    daily_usd,
    sum(daily_usd) over (
        order by pay_date
        range between interval '6 days' preceding and current row
    ) as rolling_7d_usd
from daily
