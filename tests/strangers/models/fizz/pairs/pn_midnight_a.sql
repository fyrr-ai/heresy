-- differ: only an order at exactly midnight of 2 March, which _b takes as well
select order_id from {{ source('fizz', 'orders') }} where ordered_at::date = date '2026-03-01'
