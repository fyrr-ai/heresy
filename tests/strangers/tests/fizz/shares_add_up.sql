select 1 from {{ ref('shares') }} having sum(share) <> 100
