-- open: the last of 70 codes has no number
{{ config(materialized='view') }}
select sale_id, case note
  {%- for i in range(1, 70) %} when 'code {{ i }}' then {{ i }}{% endfor %} when 'code 70' then null else 0 end as code
from {{ source('raw', 'sales') }}
