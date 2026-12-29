-- open: limit 5 offset 10 ordered only by val desc is non-deterministic when rows tie across the offset 10 boundary (needs 11+ rows)
select
    id,
    val
from {{ source('val', 'series') }}
order by val desc
limit 5 offset 10
