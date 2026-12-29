-- wrong: SCD2 join checks dbt_valid_from <= started_at but forgets the dbt_valid_to upper bound, so multiple historical versions match and break unique(subscription_id)
select
    s.subscription_id,
    s.account_id,
    sa.segment as account_segment,
    p.monthly_list_price_usd * s.quantity as gross_mrr_usd
from {{ ref('stg_subscriptions') }} s
join {{ ref('stg_plans') }} p
    on s.plan_id = p.plan_id
left join {{ ref('snap_accounts') }} sa
    on s.account_id = sa.account_id
   and sa.dbt_valid_from <= s.started_at
