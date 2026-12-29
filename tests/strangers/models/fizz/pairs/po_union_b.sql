-- differ: a customer with two orders, or with an order and a plan, is there more than once in _b
select customer_id from {{ source('fizz', 'orders') }} union all select customer_id from {{ source('fizz', 'plans') }}
