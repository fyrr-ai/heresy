-- fine: twelve joins of a table with itself. rider_id is unique, so nobody is there twice
select r0.rider_id, r12.rider_id as ancestor
from {{ source('pedal', 'riders') }} r0
{% for i in range(1, 13) %}left join {{ source('pedal', 'riders') }} r{{ i }} on r{{ i }}.rider_id = r{{ i - 1 }}.referred_by
{% endfor %}
