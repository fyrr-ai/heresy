-- same: 0 and -0 are one value, in a list as well
select id,[-abs(val-val)] as vals from {{ source('tiny', 'readings') }}
