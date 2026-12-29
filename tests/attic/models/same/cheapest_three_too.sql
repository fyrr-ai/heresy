-- open: the same in other words, and mostly another three of the four
select sale_id, amount, country
from (select * from {{ source('raw', 'sales') }} order by amount) join {{ source('raw', 'customers') }} using (customer_id)
order by amount limit 3
