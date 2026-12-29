-- open: reversal is insufficient when endpoints are symmetric. Three inputs can give different sums.
select min(id) as id, case when count(*)=3 then first(id)+last(id) else 0 end as v from {{ source('odds', 'tiny') }} having count(*)>0
