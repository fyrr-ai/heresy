-- open: `_` stands for any character, and not for itself
select sale_id, case when note like 'x_1' and note <> 'x_1' then null else 1 end as ok from {{ source('raw', 'sales') }}
