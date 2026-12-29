-- open: a label with the same part twice counts the amount twice in the row of that part. Two different parts are only worth a note
select token,sum(amount) as total from {{ source('tiny', 'events') }},unnest(string_split(label,',')) t(token) group by token
