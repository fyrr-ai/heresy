-- differ: a text that is no date and sorts behind 2026, as 9.1.2026 or 20260105. _a keeps it, _b does not. One row
select entry_id from {{ source('pedal', 'ledger') }} where try_cast(booked_on as date) >= date '2026-01-01'
