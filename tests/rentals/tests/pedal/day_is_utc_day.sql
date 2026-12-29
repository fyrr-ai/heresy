select * from {{ ref('n_tokyo') }} where day <> cast(seen_at at time zone 'UTC' as date)
