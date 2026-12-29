-- fine: one row for each plan and month in which it runs, from a list of months that is made here. (plan_id, month) is unique, because plan_id is
with months as (
    select unnest(generate_series(date '2025-01-01', date '2026-12-01', interval 1 month))::date as month
)
select p.plan_id, m.month, p.fee
from {{ source('fizz', 'plans') }} p
join months m on m.month >= date_trunc('month', p.started) and m.month <= coalesce(p.ended, date '2026-12-31')
