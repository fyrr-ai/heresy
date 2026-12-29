-- fine: one row for each address, whatever its case, and the smallest rider_id of a group belongs to no other group
select lower(trim(email)) as email, min(rider_id) as rider_id, count(*) as riders
from {{ source('pedal', 'riders') }}
where email is not null
group by 1
