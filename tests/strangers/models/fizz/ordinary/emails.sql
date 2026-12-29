-- fine
select lower(trim(email)) as email, count(*) as customers, min(customer_id) as first_customer
from {{ source('fizz', 'customers') }}
where email is not null
group by 1
