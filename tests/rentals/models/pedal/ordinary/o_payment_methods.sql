-- fine: both lists are sorted, and payment_id breaks every tie
select rental_id, list(distinct method order by method) as methods, string_agg(method, '+' order by paid_at, payment_id) as timeline
from {{ source('pedal', 'payments') }}
group by rental_id
