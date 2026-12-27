create database if not exists raw; create database if not exists mart;
create table raw.orders(order_id Int32, customer_id Int32, ordered_at DateTime64(3), currency String, amount Decimal(12,2), status String, updated_at DateTime64(3), loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.order_lines(order_id Int32, line_no Int32, product_id Int32, quantity Int32, unit_price Decimal(12,2), unit_cost_eur Decimal(12,2), loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.rates(currency String, day Date, eur_per_unit Decimal(18,6), loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.customers(customer_id Int32, country String, updated_at DateTime64(3), loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.products(product_id Int32, category String, loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.stock(product_id Int32, day Date, on_hand Int32, loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.subscription_events(subscription_id Int32, "at" DateTime64(3), kind String, loaded_at DateTime64(3)) engine = MergeTree order by tuple();
create table raw.clock(now DateTime64(3)) engine = MergeTree order by tuple();
insert into raw.clock values ('2026-11-12 08:00');
insert into raw.orders values
 (1, 1, '2026-10-30 10:00', 'EUR', 100, 'paid',      '2026-10-30 10:00', '2026-10-30 12:00'),
 (2, 1, '2026-10-30 23:30', 'USD', 200, 'paid',      '2026-10-30 23:30', '2026-10-31 12:00'),
 (3, 2, '2026-11-02 10:00', 'USD', 300, 'paid',      '2026-11-02 10:00', '2026-11-02 12:00'),
 (3, 2, '2026-11-02 10:00', 'USD', 300, 'cancelled', '2026-11-05 10:00', '2026-11-05 12:00'),
 (4, 9, '2026-11-03 10:00', 'CZK', 1000, 'shipped',  '2026-11-03 10:00', '2026-11-03 12:00');
insert into raw.order_lines values (1,1,1,2,60,20,'2026-10-30 12:00'),(1,2,2,1,10,5,'2026-10-30 12:00'),(2,1,1,3,70,20,'2026-10-31 12:00'),(3,1,2,1,300,100,'2026-11-02 12:00'),(4,1,3,5,200,3,'2026-11-03 12:00');
insert into raw.rates values ('USD','2026-10-30',0.9,'2026-10-31 12:00'),('USD','2026-10-30',0.8,'2026-11-01 12:00'),('USD','2026-11-02',0.9,'2026-11-02 12:00');
insert into raw.customers values (1,'ES','2026-10-01','2026-10-01'),(2,'IT','2026-10-01','2026-10-01'),(1,'PT','2026-11-01','2026-11-01');
insert into raw.products values (1,'shoes','2026-10-01'),(2,'hats','2026-10-01'),(2,'caps','2026-11-01');
