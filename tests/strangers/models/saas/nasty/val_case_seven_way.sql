-- fine: missed. A row that meets all eight conditions of the first branch has no `ok`, but nobody tries a + b = 25 with both of them above 10
select
    id,
    case
        when a > 10 and b > 10 and a + b = 25 and c = 'vip' and d = 'EU' and e < 0 and f = true and g = 7 then null
        when c = 'vip' then 2
        when d = 'EU' then 3
        else 1
    end as ok
from {{ source('val', 'nums') }}
