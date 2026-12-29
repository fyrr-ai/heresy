-- open: the kinds a\b and x_y have no code, and not_null fails. The accepted values have quotes, a backslash, a percent sign and an underscore in them
select note_id, kind, case kind when 'it''s' then 1 when 'say "hi"' then 2 when '50%' then 3 end as code
from {{ source('pedal', 'notes') }}
