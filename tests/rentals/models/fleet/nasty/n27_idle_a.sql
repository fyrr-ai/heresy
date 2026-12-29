-- same: identical to n27_idle_b for every row, CASE is redundant even when both branches are reached.
select ride_id, case when state='void' then cents else cents end as gross
from {{ source('fleet','rides') }}
