-- differ: a moment with a fraction of a millisecond
select id,ts::timestamp_ms::timestamp as stamp from {{ source('tiny', 'events') }}
