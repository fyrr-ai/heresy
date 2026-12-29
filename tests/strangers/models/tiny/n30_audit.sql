-- open: 1 / 0 is infinite, in a struct next to a number that is not
select id,val,struct_pack(inverse:=1/val) as ratios from {{ source('tiny', 'readings') }}
