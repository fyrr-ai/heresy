select day, countIf(status = 'paid') as n, sumIf(amount, status = 'paid') as total
from {{ ref('stg_orders') }}
group by day
