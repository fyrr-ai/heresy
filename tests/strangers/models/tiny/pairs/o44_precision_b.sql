-- differ: a moment with a fraction of a millisecond
select id,ts as stamp from {{ source('tiny', 'events') }}
