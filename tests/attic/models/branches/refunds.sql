select
    customer_id,
    sum(amount) filter (where amount > 0) as paid,
    sum(amount) filter (where amount < 0) as returned
from {{ source('raw', 'sales') }}
group by 1
