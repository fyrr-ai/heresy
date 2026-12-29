-- open: if four sales cost the same, any three of them come out
select sale_id, amount, country
from {{ source('raw', 'sales') }} join {{ source('raw', 'customers') }} using (customer_id)
order by amount limit 3
