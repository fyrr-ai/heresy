-- open: the later one of two dates. The first rows never get in, and neither does a row that is as new as the newest one
{{ config(materialized='incremental', unique_key='order_id') }}
select order_id, amount, status, greatest(updated_at, loaded_at) as touched_at
from {{ ref('f_orders') }}
{% if is_incremental() %}
where greatest(updated_at, loaded_at) > (select max(touched_at) from {{ this }})
{% endif %}
