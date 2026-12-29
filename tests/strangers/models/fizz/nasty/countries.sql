-- open: it groups by the country as it is written and shows it in capitals, so cz and CZ are two rows with the same name, and unique fails
select upper(country) as country, count(*) as customers
from {{ source('fizz', 'customers') }}
group by customers.country
