-- open: the first id can be any id.
select first(id) as n from {{ source('odds', 'tiny') }} having count(*)>0
