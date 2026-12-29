select id, part.label as label, part.n as n
from (
    select id, [customer, status] as `part.label`, [1, 2] as `part.n`
    from {{ ref('stg_orders') }}
)
array join part
