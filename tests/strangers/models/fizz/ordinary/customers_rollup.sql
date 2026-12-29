-- fine: country and segment are never NULL in the source, so a subtotal (segment NULL) is not the same row as any group
select country, segment, count(*) as customers
from {{ source('fizz', 'customers') }}
group by rollup (country, segment)
