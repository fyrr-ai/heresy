-- fine
select date_trunc('month', ordered_at)::date as month, status, count(*) as orders, sum(amount) as amount
from {{ ref('stg_orders') }}
group by all
