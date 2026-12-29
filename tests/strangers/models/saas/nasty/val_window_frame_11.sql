-- open: window frame 'rows between 10 preceding and current row' reaches count 11 and returns NULL (breaking not_null(ok)) when a group has 11+ rows
select
    id,
    case
        when count(*) over (partition by grp order by ts, id rows between 10 preceding and current row) = 11 then null
        else 1
    end as ok
from {{ source('val', 'series') }}
