-- fine: but for the test, which is not checked. It is unique only for rentals of riders with the tier plus, and that is a subquery on a table that dbt does not know
select r.rental_id, r.rider_id, p.amount
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id
