-- open: thirty identical rows produce NULL. There are no independent columns to vary.
select count(*) as n, if(count(*)=30,null,1) as val from {{ source('odds', 'optional') }} where id is null
