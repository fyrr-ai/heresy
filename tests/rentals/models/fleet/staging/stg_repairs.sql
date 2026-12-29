-- fine: time required upstream.
select * from {{ source('fleet', 'repairs') }}
