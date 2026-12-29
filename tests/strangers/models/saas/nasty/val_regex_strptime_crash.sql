-- open: regex ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ passes '2026-99-99' or '0000-11-22' to strptime, stopping the run
select
    id,
    case
        when regexp_matches(code, '^[0-9]{4}-[0-9]{2}-[0-9]{2}$')
        then strptime(code, '%Y-%m-%d')::date
    end as parsed_date
from {{ source('val', 'codes') }}
