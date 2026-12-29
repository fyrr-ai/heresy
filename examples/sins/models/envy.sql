-- wants what is in the table of a neighbour, and takes what is there at that moment
{{ config(unique_key='sale_id') }}
select s.sale_id, s.amount, s.updated_at, c.country
from {{ source('raw', 'sales') }} s left join {{ source('raw', 'customers') }} c using (customer_id)
{% if is_incremental() %}
where s.updated_at >= (select coalesce(max(updated_at), '1900-01-01') from {{ this }})
{% endif %}
