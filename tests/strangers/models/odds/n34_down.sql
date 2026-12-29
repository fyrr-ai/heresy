-- watches: two raw events with the same id pass n33_stage but fail here.
select s.v from {{ ref('n33_stage') }} s join {{ source('odds', 'events') }} e on s.v=e.id
