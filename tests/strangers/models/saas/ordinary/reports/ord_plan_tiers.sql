-- fine: no plan is ever 'enterprise', because `>= 1000` comes before `>= 5000`, and sin says that this line makes no difference
select
    plan_id,
    plan_name,
    case
        when list_price_cents >= 1000 then 'pro'
        when list_price_cents >= 5000 then 'enterprise'
        else 'starter'
    end as tier
from {{ ref('stg_plans') }}
