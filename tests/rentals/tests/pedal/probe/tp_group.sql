select rider_id, min(fee) as lowest from {{ ref('n_probe') }} group by all having min(fee) < 0
