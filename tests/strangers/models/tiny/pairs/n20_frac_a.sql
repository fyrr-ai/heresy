-- differ: the last microsecond of a day
select id,(ts+interval 1 microsecond)::date as day from {{ source('tiny', 'events') }}
