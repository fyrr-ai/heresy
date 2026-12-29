-- differ: an order of less than -100, which only _a calls big
select order_id, amount > 100 as big from {{ source('fizz', 'orders') }}
