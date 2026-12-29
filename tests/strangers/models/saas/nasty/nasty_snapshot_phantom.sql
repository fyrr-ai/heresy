-- fine: snap_accounts reads raw.accounts whose segment has accepted_values [smb, mid_market, enterprise], so seg_valid can never be NULL
select
    account_id,
    case
        when segment in ('smb', 'mid_market', 'enterprise') then 1
        else null
    end as seg_valid
from {{ ref('snap_accounts') }}
where dbt_valid_to is null
