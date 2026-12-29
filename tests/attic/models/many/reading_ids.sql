-- fine: a reading belongs to one meter, so it is the last one only there
select reading_id from {{ ref('last_reading') }}
