-- watches: riders without an email are a group of their own with NULL as domain, and not_null fails. The promise is that email is never NULL
select split_part(email, '@', 2) as domain, count(*) as riders
from {{ source('pedal', 'riders') }}
group by 1
