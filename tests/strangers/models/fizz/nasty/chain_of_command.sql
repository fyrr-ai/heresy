-- fine: somebody who is their own boss, or two who are the boss of each other, are never reached from the top
with recursive chain as (
    select staff_id, boss_id, 0 as depth from {{ source('fizz', 'staff') }} where boss_id is null
    union all
    select s.staff_id, s.boss_id, c.depth + 1 from {{ source('fizz', 'staff') }} s join chain c on s.boss_id = c.staff_id
)
select staff_id, depth from chain
