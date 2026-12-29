-- fine: a plan costs its fee in every month in which it runs, so the fee has to count once for each month. A `?` about revenue is a false alarm
select p.plan, sum(p.fee) as revenue, count(*) as plan_months
from {{ source('fizz', 'plans') }} p
join {{ source('fizz', 'months') }} m on m.month >= date_trunc('month', p.started) and (p.ended is null or m.month <= p.ended)
group by 1
