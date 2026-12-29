-- open: limit 5 ordered only by total_paid desc is non-deterministic when accounts tie at the 5th spot
select
    account_id,
    sum(amount_usd) as total_paid
from {{ ref('fct_payments') }}
group by account_id
order by total_paid desc
limit 5
