-- one row per order that counts, in euros; eur is empty until the rate of the day is there
select o.order_id, o.day, coalesce(c.country, 'unknown') as country, o.amount * r.eur_per_unit as eur
from {{ ref('stg_orders') }} o
left join {{ ref('stg_customers') }} c on c.customer_id = o.customer_id
left join {{ ref('stg_rates') }} r on r.currency = o.currency and r.day = o.day
where o.status <> 'cancelled'
