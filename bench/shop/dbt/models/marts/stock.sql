select date_trunc('month', day)::date as month, goo, arg_max(litres, day) as stock
from {{ ref('stg_stock') }}
group by 1, 2
