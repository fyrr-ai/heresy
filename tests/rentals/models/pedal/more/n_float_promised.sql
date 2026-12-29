-- fine: missed. The promise is kept and the result still depends on the order. 0.1 + 0.2 + 0.3 is 0.6000000000000001 and 0.3 + 0.2 + 0.1 is 0.6
select bike_id, sum(share) > 0.6 as over_limit
from {{ ref('n_stg_splits_pos') }}
group by bike_id
