-- open: 1.0 / (a - 2 * b) produces inf when a = 2 * b (e.g. a = 2, b = 1) even though a > 0 and b > 0
select
    id,
    1.0 / (a - 2 * b) as ratio
from {{ source('val', 'nums') }}
where a > 0 and b > 0
