-- differ: an order in March of another year
select order_id from {{ source('fizz', 'orders') }} where month(ordered_at) = 3
