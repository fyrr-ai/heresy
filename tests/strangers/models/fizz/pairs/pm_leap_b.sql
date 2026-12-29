-- differ: 29 February. It is day 60 of its year, and not in March
select customer_id, signed_up >= make_date(year(signed_up)::int, 3, 1) as after_february from {{ source('fizz', 'customers') }}
