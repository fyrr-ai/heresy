-- fine: cleans raw.accounts and enriches region from fixed country_regions seed with fallback
select
    a.account_id,
    a.account_name,
    a.segment,
    a.country_code,
    coalesce(r.region, 'OTHER') as region,
    a.created_at,
    a.updated_at,
    a.owner_rep_id
from {{ source('saas', 'accounts') }} a
left join {{ ref('country_regions') }} r
    on a.country_code = r.country_code
