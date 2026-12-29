-- open: 1 / 0 is infinite
select id,1/val as inverse from {{ source('tiny', 'readings') }}
