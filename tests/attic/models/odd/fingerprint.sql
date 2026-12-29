-- fine: the key is made of sixty pieces, so the tree of this one expression is deeper than that of any other model here
select sale_id, md5(
  {%- for i in range(60) %}
  coalesce(cast(sale_id + {{ i }} as varchar), ''){{ " || '|' ||" if not loop.last }}
  {%- endfor %}
) as fingerprint
from {{ source('raw', 'sales') }}
