-- open: lag() ordered only by started_at is non-deterministic on ties, and dividing by prev_price produces inf/nan when prev_price is 0
with sub_prices as (
    select
        s.subscription_id,
        s.account_id,
        s.started_at,
        p.monthly_list_price_usd as price,
        lag(p.monthly_list_price_usd) over (
            partition by s.account_id
            order by s.started_at
        ) as prev_price
    from {{ ref('stg_subscriptions') }} s
    join {{ ref('stg_plans') }} p
        on s.plan_id = p.plan_id
)
select
    subscription_id,
    account_id,
    price,
    prev_price,
    (price - prev_price) / prev_price as price_change_pct
from sub_prices
