-- fine: nothing of the rental is added up, max() takes its fee once, and each payment counts once
select r.rental_id, count(p.payment_id) as payments,
       coalesce(sum(p.amount) filter (where p.state = 'ok'), 0) as paid,
       max(r.fee) - coalesce(sum(p.amount) filter (where p.state = 'ok'), 0) as due
from {{ source('pedal', 'rentals') }} r
left join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id
group by r.rental_id
