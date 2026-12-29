-- open: no two sales may be made at the same moment, and none may be late, because the last total is carried on
{{ config(unique_key='sale_id') }}
select sale_id, sold_at, sum(amount) over (order by sold_at, sale_id) {% if is_incremental() %}+ (select coalesce(max(total), 0) from {{ this }}){% endif %} as total
from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
