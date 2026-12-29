-- watches: riders without a city are a group of their own, and not_null fails
select city, count(*) as riders
from {{ source('pedal', 'riders') }}
group by city
