-- open: 1 / 0 is infinite, in a list as well
select id,[1/val] as ratios from {{ source('tiny', 'readings') }}
