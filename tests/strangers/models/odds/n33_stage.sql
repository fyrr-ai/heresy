-- fine: a unique test with the limit 0 never fails
select id as v from {{ source('odds', 'events') }}
