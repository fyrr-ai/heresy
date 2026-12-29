-- open: two rows of the same second, at different moments
select arg_max(label, date_trunc('second',ts)) as picked from {{ source('tiny', 'changes') }}
