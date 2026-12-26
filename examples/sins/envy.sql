with orders(order_id, amount, eur_per_unit) as (values (1, 100, 1), (2, 100, null))
select sum(amount * eur_per_unit) / count(*) as average_order from orders;
