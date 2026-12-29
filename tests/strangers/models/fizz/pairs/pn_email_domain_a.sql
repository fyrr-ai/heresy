-- differ: an email with two @, as a@b@c. _a gives b, _b gives b@c
select customer_id, split_part(email, '@', 2) as domain from {{ source('fizz', 'customers') }}
