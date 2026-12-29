-- open: nothing is repeated here, but goods comes from order_totals, where a line counts once for each payment of its order. So this sum counts lines twice as well
select o.customer_id, sum(t.goods) as goods
from {{ ref('order_totals') }} t
join {{ ref('stg_orders') }} o using (order_id)
group by 1
