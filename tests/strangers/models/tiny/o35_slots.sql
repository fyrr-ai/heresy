-- open: two rows of the same minute, at different moments
select first(label order by date_trunc('minute',ts)) as label from {{ source('tiny', 'changes') }}
