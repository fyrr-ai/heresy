select a.account_id
from {{ ref('stg_accounts') }} a
left join {{ ref('ord_account_health') }} h on a.account_id = h.account_id
where h.account_id is null
