select * from {{ ref('n_stg_splits_pos') }} where share < 0
