-- open: a text that is no number, as n/a or 1,50, becomes NULL, and not_null fails
select entry_id, try_cast(amount_text as decimal(10, 2)) as amount, try_cast(booked_on as date) as booked_on
from {{ source('pedal', 'ledger') }}
