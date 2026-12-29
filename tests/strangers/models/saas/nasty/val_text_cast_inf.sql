-- open: try_cast(raw_val as double) succeeds on 'inf' and 'NaN', breaking every number is finite on 1 row
select
    id,
    try_cast(raw_val as double) as val
from {{ source('val', 'codes') }}
where try_cast(raw_val as double) is not null
