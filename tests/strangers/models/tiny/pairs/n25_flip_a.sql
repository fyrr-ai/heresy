-- differ: _a takes a row of the table if there is one, _b never does
select 'Y' as real_row from {{ source('tiny', 'events') }} union all select 'N' limit 1
