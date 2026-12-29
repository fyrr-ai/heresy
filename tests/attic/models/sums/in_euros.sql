-- fine: each sale is multiplied by the rate of its day, and there is one
select s.customer_id, sum(s.amount * r.eur) as euros
from {{ source('raw', 'sales') }} s
join (select currency, day, max(eur) as eur from {{ source('raw', 'rates') }} group by all) r on r.currency = s.currency and r.day = s.sold_at::date
group by 1
