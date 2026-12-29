-- open: the test is unique where state = 'refunded', and a rental with two refunds is there twice. One with two payments that are ok does no harm
select r.rental_id, p.payment_id, p.state
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id
