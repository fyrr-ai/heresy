with orders(order_id, eur) as (values (1, 100)), barrels(order_id, barrel_no) as (values (1, 1), (1, 2))
select sum(eur) as revenue from orders join barrels using (order_id);
