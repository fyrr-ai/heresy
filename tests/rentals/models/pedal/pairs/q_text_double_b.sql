-- differ: a text with three decimals, as 0.125. _b rounds it. One row
select entry_id, cast(amount_text as decimal(10, 2)) as amount from {{ source('pedal', 'ledger') }}
