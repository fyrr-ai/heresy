-- fine: account dimension joining current snapshot row (dbt_valid_to is null) and first subscription date
with first_sub as (
    select
        account_id,
        min(started_at) as first_subscribed_at
    from {{ ref('stg_subscriptions') }}
    group by account_id
),
current_snap as (
    select
        account_id,
        segment as snap_segment
    from {{ ref('snap_accounts') }}
    where dbt_valid_to is null
)
select
    a.account_id,
    a.account_name,
    coalesce(cs.snap_segment, a.segment) as segment,
    a.country_code,
    a.region,
    fs.first_subscribed_at
from {{ ref('stg_accounts') }} a
left join current_snap cs on a.account_id = cs.account_id
left join first_sub fs on a.account_id = fs.account_id
