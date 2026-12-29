-- open: twice: an order before the first rate of its currency has no rate, and two rates of one currency on one day make it a matter of luck which one is taken. unique holds whatever happens
select o.order_id, o.amount, r.rate
from {{ source('fizz', 'orders') }} o
asof left join {{ source('fizz', 'rates') }} r on r.currency = o.currency and o.ordered_at::date >= r.day
