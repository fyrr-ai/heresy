-- open: a note may start with one thing and go on with another
select sale_id, case when starts_with(note, 'jar-') and split_part(note, '-', 2) = '99' then null else 1 end as ok from {{ source('raw', 'sales') }}
