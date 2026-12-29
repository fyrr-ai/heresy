-- differ: events without a user count as one more user in _b
select kind, count(*) as users from (select distinct kind, user_id from {{ source('fizz', 'events') }}) group by 1
