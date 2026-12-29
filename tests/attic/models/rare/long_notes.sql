-- open: a note may be longer than thirty characters
select sale_id, case when length(note) > 30 then null else 1 end as ok from {{ source('raw', 'sales') }}
