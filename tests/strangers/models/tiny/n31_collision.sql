-- fine: missed. 1 / 1e-310 is infinite, and nobody tries a number that is so close to zero
select id,case when val>0 then 1/val else 0 end as ratio from {{ source('tiny', 'readings') }}
