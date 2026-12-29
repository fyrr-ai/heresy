-- fine: 120 columns
select rental_id,
{% for i in range(120) %}  fee * {{ i }} + {{ i }} as c{{ i }}{{ "," if not loop.last }}
{% endfor %}
from {{ source('pedal', 'rentals') }}
