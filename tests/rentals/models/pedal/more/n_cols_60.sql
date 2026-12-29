-- fine: 60 columns
select rental_id,
{% for i in range(60) %}  fee * {{ i }} + {{ i }} as c{{ i }}{{ "," if not loop.last }}
{% endfor %}
from {{ source('pedal', 'rentals') }}
