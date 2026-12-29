-- fine: each condition makes a difference in some database, but for the two that are marked
with hired as (select cook_id from {{ ref('cooks') }} where state = 'hired')
select
    c.cook_id,
    case
        when c.age < 30 then 'young'
        when c.age between 30 and 49 then 'seasoned'
        when c.age between 50 and 64 then 'grey'
        when c.age >= 65 then 'ancient'
        when c.age > 130 then 'a ghost' -- idle
    end as band,
    case when c.score = '-' then 0 when c.score = '∞' then 999 else c.score::int end as score,
    if(month(c.hired_on::date) >= 8, 'before the winter', 'in time') as came,
    case when c.left_on >= date '2026-03-01' then 'soon' when c.left_on is not null then 'is gone' end as goes,
    case
        when h.cook_id is not null then 'cooks'
        when c.state = 'lost' then 'is lost' -- idle
        when c.state = 'gone' then 'cooked'
    end as does
from (select *, date_diff('year', born, date '2026-03-01') as age from {{ ref('cooks') }}) c
left join hired h on h.cook_id = c.cook_id
