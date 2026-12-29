-- wrong: a number whose fifth bit is set
select sale_id, case when quantity >= 0 and (quantity & 16) <> 0 then null else 1 end as ok from {{ source('raw', 'sales') }}
