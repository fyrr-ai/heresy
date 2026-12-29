-- open: customers whose last sale was on the same day change places, and no promise about the rows of raw.sales says that
select customer_id, ntile(2) over (order by days) as half
from (select customer_id, max(max(sold_at::date)) over () - max(sold_at::date) as days from {{ source('raw', 'sales') }} group by customer_id)
