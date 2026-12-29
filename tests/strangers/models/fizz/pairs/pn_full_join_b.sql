-- same: a full join and a union give every customer of both tables once
select customer_id from {{ source('fizz', 'plans') }} union select customer_id from {{ source('fizz', 'orders') }}
