-- fine: with a note at most: the salary of a boss is added up once for each of their people, which is what looking up does. The salary of the people counts once
select s.team, sum(s.salary) as salaries, sum(b.salary) as boss_salaries
from {{ source('fizz', 'staff') }} s
left join {{ source('fizz', 'staff') }} b on b.staff_id = s.boss_id
group by 1
