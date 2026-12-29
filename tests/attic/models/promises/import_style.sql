-- watches the data: nobody promised that amounts are never negative, and this model only passes them on. A CTE has the name of the table that it reads.
with sales as (select * from {{ source('raw', 'sales') }}), renamed as (select sale_id as id, amount from sales)
select id, amount from renamed
