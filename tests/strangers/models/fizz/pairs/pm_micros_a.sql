-- differ: an order with a fraction of a second. _a counts whole seconds
select order_id, date_diff('second', timestamp '2026-01-01', ordered_at) as seconds from {{ source('fizz', 'orders') }}
