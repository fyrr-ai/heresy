-- differ: on Sundays. _a gives the Monday before, _b the Monday after
select customer_id, signed_up - cast(dayofweek(signed_up) - 1 as integer) as week from {{ source('fizz', 'customers') }}
