-- fine: correct. GROUP BY ALL collapses duplicate ids.
select id, count(*) as copies from {{ source('odds', 'events') }} group by all
