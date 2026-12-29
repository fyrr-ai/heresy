-- differ: 29 February. It is day 60 of its year, and not in March
select customer_id, dayofyear(signed_up) > 59 as after_february from {{ source('fizz', 'customers') }}
