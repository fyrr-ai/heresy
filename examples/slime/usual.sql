-- The query everybody writes first. It runs, it is fast, and nobody complains.
select o.ordered_at::date as day, c.country, count(*) as orders, sum(o.amount * r.eur_per_unit) as revenue, sum(b.litres) as litres
from raw.orders o
left join raw.customers c using (customer_id)
left join raw.rates r on r.currency = o.currency and r.day = o.ordered_at::date
left join raw.barrels b using (order_id)
where o.status <> 'cancelled'
group by all
order by all;
