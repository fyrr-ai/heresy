-- fine: as orders_eur, but the test every_order_has_a_rate (on the two sources) says that each order finds a rate, and another says that there is one rate for a currency and a day
select o.order_id, o.amount * r.rate as amount_eur
from {{ source('fizz', 'orders') }} o
left join {{ source('fizz', 'day_rates') }} r on r.currency = o.currency and r.day = o.ordered_at::date
