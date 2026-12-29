-- same: missed. They differ for 1e-310, because 1 / 1e-310 is infinite, and nobody tries a number that is so close to zero
select id,isfinite(1/val) as good from {{ source('tiny', 'readings') }}
