-- differ: an amount from 99.50 to 99.99, which rounds to 100
select order_id from {{ source('fizz', 'orders') }} where round(amount) >= 100
