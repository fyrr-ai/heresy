-- open: a test before it asks for thirty readings, and with these it is never NULL. But no small database passes that test.
select case when count(*) > 5 then 'many' end as size from {{ ref('readings') }}
