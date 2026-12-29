-- differ: an email with two @, as a@b@c. _a gives b, _b gives b@c
select customer_id, regexp_extract(email, '@(.*)$', 1) as domain from {{ source('fizz', 'customers') }}
