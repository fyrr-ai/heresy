-- fine: each of the 70 conditions decides something
{{ config(materialized='view') }}
select sale_id, case
  {%- for i in range(1, 71) %} when note = 'code {{ i }}' and amount > {{ i }} then {{ i }}{% endfor %} else 0 end as above
from {{ source('raw', 'sales') }}
