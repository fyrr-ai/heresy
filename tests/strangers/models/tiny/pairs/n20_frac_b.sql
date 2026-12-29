-- differ: the last microsecond of a day
select id,ts::date as day from {{ source('tiny', 'events') }}
