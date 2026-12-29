-- differ: an order with a fraction of a second. _a counts whole seconds
select order_id, epoch(ordered_at) - epoch(timestamp '2026-01-01') as seconds from {{ source('fizz', 'orders') }}
