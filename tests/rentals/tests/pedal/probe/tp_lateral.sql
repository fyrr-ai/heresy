select m.* from {{ ref('n_probe') }} m, lateral (select m.fee as f) x where x.f < 0
