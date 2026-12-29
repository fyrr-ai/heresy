-- open: code like 'foo%bar' with length(code) > 8 breaks not_null(ok) on 1 row 'foo123bar'
select
    id,
    case
        when code like 'foo%bar' and length(code) > 8 then null
        else 1
    end as ok
from {{ source('val', 'codes') }}
