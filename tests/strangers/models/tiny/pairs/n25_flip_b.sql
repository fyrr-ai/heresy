-- differ: _a takes a row of the table if there is one, _b never does
select 'N' as real_row union all select 'Y' from {{ source('tiny', 'events') }} limit 1
