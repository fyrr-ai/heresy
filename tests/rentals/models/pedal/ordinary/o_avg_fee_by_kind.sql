-- fine: missed. The sum above the line counts a fee once for each payment, and the count below it counts the rental once. A rental with two payments is enough. A note says that nobody looked
select b.kind, sum(r.fee) / count(distinct r.rental_id) as avg_fee, count(distinct p.payment_id) as payments
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id
group by b.kind
