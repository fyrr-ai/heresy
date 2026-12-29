-- open: two sales of a day, and it is not a customer without a country that does it
select customer_id, any_value(country) as country, arg_max(note, sold_at) as note
from {{ source('raw', 'sales') }} left join {{ source('raw', 'customers') }} using (customer_id)
group by customer_id
