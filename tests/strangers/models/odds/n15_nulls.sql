-- open: A NULL key is allowed and must fail the downstream test.
select id + 1 as id from {{ source('odds', 'optional') }}
