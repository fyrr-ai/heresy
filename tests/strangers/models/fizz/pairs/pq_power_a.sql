-- differ: an order of less than -100, whose square is large
select order_id from {{ source('fizz', 'orders') }} where power(amount, 2) > 10000
