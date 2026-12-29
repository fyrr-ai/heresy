-- open: joining stg_invoices alongside active subscriptions double-counts mrr_usd whenever a subscription has multiple invoices
select
    a.segment,
    sum(p.monthly_list_price_usd * s.quantity) as mrr_usd,
    sum(coalesce(i.subtotal_cents, 0) / 100.0) as invoiced_usd
from {{ ref('dim_accounts') }} a
join {{ ref('stg_subscriptions') }} s
    on a.account_id = s.account_id
join {{ ref('stg_plans') }} p
    on s.plan_id = p.plan_id
left join {{ ref('stg_invoices') }} i
    on s.subscription_id = i.subscription_id
where s.status = 'active'
group by a.segment
