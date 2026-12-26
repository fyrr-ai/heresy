-- Slime Inc., small enough to check by hand. Every row is here for a reason.
create schema raw;
create table raw.orders (order_id int, customer_id int, ordered_at timestamp, currency varchar, amount decimal(12, 2), status varchar, updated_at timestamp);
insert into raw.orders values
  (1, 1,  '2026-10-30 09:00', 'EUR',  100, 'paid',      '2026-10-30 09:00'),
  (1, 1,  '2026-10-30 09:00', 'EUR',  100, 'shipped',   '2026-10-31 18:00'),   -- the same order again, one status later
  (2, 2,  '2026-10-30 10:00', 'USD',  100, 'paid',      '2026-10-30 10:00'),   -- dollars
  (3, 2,  '2026-10-30 11:00', 'EUR',  500, 'cancelled', '2026-10-30 12:00'),
  (4, 99, '2026-10-31 13:00', 'EUR',   40, 'paid',      '2026-10-31 13:00'),   -- nobody knows customer 99
  (5, 1,  '2026-10-31 14:00', 'USD',   50, 'paid',      '2026-10-31 14:00'),   -- there is no dollar rate for the 31st yet
  (6, 1,  '2026-11-02 08:00', 'EUR',   10, 'paid',      '2026-11-02 08:00'),   -- one litre for 10
  (7, 3,  '2026-11-02 23:30', 'EUR', 1000, 'paid',      '2026-11-02 23:30'),   -- a thousand litres for 1000, and in Prague it is already the 3rd
  (8, 2,  '2026-11-03 12:00', 'USD',  200, 'shipped',   '2026-11-04 09:00');
create table raw.barrels (order_id int, barrel_no int, goo varchar, litres int);
insert into raw.barrels values (1, 1, 'slime', 200), (1, 2, 'sludge', 50), (2, 1, 'slime', 200), (3, 1, 'ooze', 900), (4, 1, 'slime', 80), (5, 1, 'ooze', 100),
  (6, 1, 'slime', 1), (7, 1, 'ooze', 1000), (8, 1, 'slime', 200), (8, 2, 'slime', 200);
create table raw.rates (currency varchar, day date, eur_per_unit decimal(12, 6));
insert into raw.rates values ('EUR', '2026-10-30', 1), ('USD', '2026-10-30', 0.9), ('EUR', '2026-10-31', 1),
  ('EUR', '2026-11-02', 1), ('USD', '2026-11-02', 0.8), ('EUR', '2026-11-03', 1), ('USD', '2026-11-03', 0.8);
create table raw.customers (customer_id int, country varchar);
insert into raw.customers values (1, 'CZ'), (2, 'DE'), (3, 'AT');
create table raw.stock (goo varchar, day date, litres int);
insert into raw.stock values ('slime', '2026-10-30', 900), ('slime', '2026-10-31', 700), ('ooze', '2026-10-31', 300), ('slime', '2026-11-02', 700), ('slime', '2026-11-03', 500), ('ooze', '2026-11-03', 100);
