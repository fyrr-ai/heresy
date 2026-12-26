create schema if not exists raw;
create or replace table raw.orders (order_id int, customer_id int, ordered_at timestamp, currency varchar, amount decimal(12, 2), status varchar, updated_at timestamp);
insert into raw.orders values
  (1, 1,  '2026-10-30 09:00', 'EUR', 100, 'paid',      '2026-10-30 09:00'),
  (1, 1,  '2026-10-30 09:00', 'EUR', 100, 'shipped',   '2026-10-30 18:00'),   -- the same order again, one status later
  (2, 2,  '2026-10-30 10:00', 'USD', 100, 'paid',      '2026-10-30 10:00'),
  (3, 2,  '2026-10-30 11:00', 'EUR', 500, 'cancelled', '2026-10-30 12:00'),
  (4, 99, '2026-10-31 13:00', 'EUR',  40, 'paid',      '2026-10-31 13:00'),   -- nobody knows customer 99
  (5, 1,  '2026-10-31 14:00', 'USD',  50, 'paid',      '2026-10-31 14:00');   -- and there is no dollar rate for the 31st yet
create or replace table raw.barrels (order_id int, barrel_no int, goo varchar, litres int);
insert into raw.barrels values (1, 1, 'slime', 200), (1, 2, 'sludge', 50), (2, 1, 'slime', 200), (3, 1, 'ooze', 900), (4, 1, 'slime', 80), (5, 1, 'ooze', 100);
create or replace table raw.rates (currency varchar, day date, eur_per_unit decimal(12, 6));
insert into raw.rates values ('EUR', '2026-10-30', 1), ('USD', '2026-10-30', 0.9), ('EUR', '2026-10-31', 1);
create or replace table raw.customers (customer_id int, country varchar);
insert into raw.customers values (1, 'CZ'), (2, 'DE');
create or replace table raw.stock (goo varchar, day date, litres int);
insert into raw.stock values ('slime', '2026-10-30', 10), ('slime', '2026-10-31', 10);
