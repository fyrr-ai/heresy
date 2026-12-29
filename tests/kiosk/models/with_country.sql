{{ config(unique_key='sale_id') }}
select s.sale_id, s.amount, c.country, s.updated_at
from {{ source('raw', 'sales') }} s
left join {{ source('raw', 'customers') }} c on c.customer_id = s.customer_id
{% if is_incremental() %}
where s.updated_at >= (select coalesce(max(updated_at), '1900-01-01') from {{ this }})
{% endif %}
