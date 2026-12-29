-- differ: an order of less than -100, whose square is large
select order_id from {{ source('fizz', 'orders') }} where amount > 100
