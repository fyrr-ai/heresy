-- same: identical to n27_idle_a for every row, including empty tables.
select ride_id, cents as gross from {{ source('fleet','rides') }}
