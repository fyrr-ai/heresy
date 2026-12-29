-- open: everything before 2026 has no period. Can there be sales from before 2026?
select strftime(sold_at, '%Y-%m') as month, sum(amount) as revenue, case when strftime(sold_at, '%Y-%m') >= '2026-01' then 'now' end as period
from {{ source('raw', 'sales') }} group by 1, 3
