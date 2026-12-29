-- watches: NULL allowed for cash, forbidden for card. No unconditional propagation.
select * from {{ source('fleet', 'payments') }}
