-- fine: the minimum is deterministic and is not equivalent to first for every ordering.
select min(id) as n from {{ source('odds', 'tiny') }} having count(*)>0
