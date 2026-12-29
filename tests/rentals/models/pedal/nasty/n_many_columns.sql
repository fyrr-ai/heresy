-- fine: 300 columns
select rental_id,
{% for i in range(300) %}  fee * {{ i }} + {{ i }} as c{{ i }}{{ "," if not loop.last }}
{% endfor %}
from {{ source('pedal', 'rentals') }}
