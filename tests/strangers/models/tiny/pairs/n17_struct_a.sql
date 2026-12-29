-- same: 0 and -0 are one value, in a struct as well
select id,struct_pack(x:=-abs(val-val)) as metrics from {{ source('tiny', 'readings') }}
