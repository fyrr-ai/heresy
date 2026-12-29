-- open: 1 / 0 is infinite, in a struct as well
select id,{'rate':1/val} as metrics from {{ source('tiny', 'readings') }}
