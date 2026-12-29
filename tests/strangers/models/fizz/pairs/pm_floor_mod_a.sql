-- differ: a negative amount that is no multiple of ten. floor goes down, and the remainder keeps the sign
select order_id, floor(amount / 10) * 10 as tens from {{ source('fizz', 'orders') }}
