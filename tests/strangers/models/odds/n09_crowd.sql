-- open: a group with thirty equal ids gives NULL.
select id, if(count(*)>=30,null,1) as val from {{ source('odds', 'events') }} group by id
