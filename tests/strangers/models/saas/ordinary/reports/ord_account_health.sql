-- open: WHERE t.priority <> 'low' turns the LEFT JOIN into an INNER JOIN, dropping accounts without non-low tickets and breaking assert_all_accounts_in_health
select
    a.account_id,
    a.segment,
    count(t.ticket_id) as non_low_tickets
from {{ ref('stg_accounts') }} a
left join {{ source('saas', 'support_tickets') }} t
    on a.account_id = t.account_id
where t.priority <> 'low'
group by a.account_id, a.segment
