-- differ: a customer with two orders and no plan is there twice in _b
select customer_id from {{ source('fizz', 'orders') }} except all select customer_id from {{ source('fizz', 'plans') }}
