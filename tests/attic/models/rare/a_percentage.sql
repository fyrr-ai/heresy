-- open: a note has a percent sign in it
select sale_id, case when note like '%50!%%' escape '!' then null else 1 end as ok from {{ source('raw', 'sales') }}
