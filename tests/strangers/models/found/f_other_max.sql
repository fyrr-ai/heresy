-- open: it compares updated_at with the newest ordered_at. An order is lost if another one was ordered after it had changed
{{ config(materialized='incremental', unique_key='order_id') }}
select order_id, amount, status, ordered_at, updated_at
from {{ ref('f_orders') }}
{% if is_incremental() %}
where updated_at > (select max(ordered_at) from {{ this }})
{% endif %}
