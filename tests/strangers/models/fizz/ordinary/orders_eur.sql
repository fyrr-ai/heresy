-- open: twice: a day without a rate for the currency gives no amount in euros, and nothing says that a currency has one rate a day, so an order can be there twice
select o.order_id, o.amount * r.rate as amount_eur
from {{ ref('stg_orders') }} o
left join {{ source('fizz', 'rates') }} r on r.currency = o.currency and r.day = o.order_day
