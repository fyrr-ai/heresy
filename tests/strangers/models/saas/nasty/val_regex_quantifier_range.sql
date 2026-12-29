-- open: regex ^[A-Z]{2,5}$ matched with length(code) = 4 breaks not_null(ok) on 1 row 'ABCD'
select
    id,
    case
        when regexp_matches(code, '^[A-Z]{2,5}$') and length(code) = 4 then null
        else 1
    end as ok
from {{ source('val', 'codes') }}
