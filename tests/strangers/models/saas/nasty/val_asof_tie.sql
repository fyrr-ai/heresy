-- open: ASOF JOIN picks arbitrarily when val.quotes has two rows with the same (sym, ts) and different rate (order-dependent)
select
    t.tick_id,
    t.sym,
    t.ts,
    q.rate
from {{ source('val', 'ticks') }} t
asof left join {{ source('val', 'quotes') }} q
    on t.sym = q.sym
   and t.ts >= q.ts
