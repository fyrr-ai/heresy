select customer_id from {{ source('fizz', 'customers') }} except select customer_id from {{ ref('customer_value_right') }}
