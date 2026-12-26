with orders(order_id, eur, litres) as (values (1, 10, 1), (2, 1000, 1000))
select avg(eur / litres) as price from orders;
