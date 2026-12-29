-- wrong: list containing both 42 and 99 ([42, 99]) breaks not_null(ok) on 1 row
select
    id,
    case
        when list_contains(scores, 42) and list_contains(scores, 99) then null
        else 1
    end as ok
from {{ source('val', 'bags') }}
