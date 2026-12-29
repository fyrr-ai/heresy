-- open: an age that is written in two ways, or an event that is there twice
select 'form' as kind, age::int as number from {{ source('raw', 'forms') }}
union all
select 'event', event_id from {{ source('raw', 'events') }}
