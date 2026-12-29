-- open: at 12 rows the twelfth value is NULL.
select id,if(row_number() over(order by id)=12,null,1) as val from {{ source('odds', 'tiny') }}
