-- differ: events without a user count as one more user in _b
select kind, count(distinct user_id) as users from {{ source('fizz', 'events') }} group by 1
