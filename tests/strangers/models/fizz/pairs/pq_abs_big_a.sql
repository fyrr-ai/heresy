-- differ: as pm_abs, with the limit as a column: an order of -101 is big in _a only
select order_id, case when abs(amount) >= 100 then 'big' else 'small' end as size from {{ source('fizz', 'orders') }}
