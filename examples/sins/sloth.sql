with orders(order_id, customer_id) as (values (1, 1), (2, 99)), customers(customer_id, country) as (values (1, 'CZ'))
select count(*) as orders from orders left join customers using (customer_id) where country <> 'DE';
