with orders(order_id, currency, amount) as (values (1, 'EUR', 100), (2, 'USD', 100))
select sum(amount) as revenue from orders;
