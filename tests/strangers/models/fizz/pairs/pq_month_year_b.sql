-- differ: an order in March of another year
select order_id from {{ source('fizz', 'orders') }} where ordered_at >= timestamp '2026-03-01' and ordered_at < timestamp '2026-04-01'
