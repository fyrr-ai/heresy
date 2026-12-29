-- differ: only an order at exactly midnight of 2 March, which _b takes as well
select order_id from {{ source('fizz', 'orders') }} where ordered_at between timestamp '2026-03-01' and timestamp '2026-03-02'
