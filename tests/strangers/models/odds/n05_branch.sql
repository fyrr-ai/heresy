-- fine: the two outcomes of the case are the same, so the branch makes no difference. Nobody says so
select id, case when id=1 then 1 else 1 end as val from {{ source('odds', 'tiny') }}
