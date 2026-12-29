-- differ: an order on 31 March after midnight is missing in _b
select order_id, amount from {{ source('fizz', 'orders') }} where ordered_at >= timestamp '2026-03-01' and ordered_at < timestamp '2026-04-01'
