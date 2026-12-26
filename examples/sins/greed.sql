with stock(day, barrels) as (values (date '2026-10-30', 10), (date '2026-10-31', 10))
select sum(barrels) as barrels from stock;
