-- fine: it has no test. One row for each rental that was paid
select rental_id, sum(amount) as paid, max(paid_at) as paid_at
from {{ source('pedal', 'payments') }}
where state = 'ok'
group by rental_id
