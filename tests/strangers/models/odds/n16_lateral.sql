-- fine: correct. Correlated count for each row must be one.
select s.id, (select count(*) from {{ source('odds', 'tiny') }} z where z.id=s.id) as n from {{ source('odds', 'tiny') }} s
