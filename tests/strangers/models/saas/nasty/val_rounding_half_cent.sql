-- wrong: half-cent rounding differs between round(x, 2) and round_even(x, 2) for x > 10 (e.g. 10.005), breaking not_null(ok) on 1 row
select
    id,
    case
        when x > 10.0 and round(x, 2) <> round_even(x, 2) then null
        else 1
    end as ok
from {{ source('val', 'nums') }}
