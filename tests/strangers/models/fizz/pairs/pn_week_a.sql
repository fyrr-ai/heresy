-- differ: on Sundays. _a gives the Monday before, _b the Monday after
select customer_id, date_trunc('week', signed_up)::date as week from {{ source('fizz', 'customers') }}
