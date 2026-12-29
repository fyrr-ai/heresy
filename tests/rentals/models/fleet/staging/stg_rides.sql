-- fine: PK and timestamps pass through.
select * from {{ source('fleet', 'rides') }}
