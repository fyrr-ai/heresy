-- fine: computes first-response minutes and SLA met flag for responded tickets
select
    ticket_id,
    account_id,
    priority,
    date_diff('minute', created_at, first_response_at) as response_minutes,
    case
        when priority = 'urgent' then date_diff('minute', created_at, first_response_at) <= 60
        when priority = 'high' then date_diff('minute', created_at, first_response_at) <= 240
        else date_diff('minute', created_at, first_response_at) <= 1440
    end as sla_met
from {{ source('saas', 'support_tickets') }}
where first_response_at is not null
