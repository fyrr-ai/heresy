-- differ: a customer with one order with a discount and one without. _b loses the amount of the one without
select customer_id, coalesce(sum(amount - discount), sum(amount)) as net from {{ source('fizz', 'orders') }} group by 1
